use crate::{
    model::{
        Entry, Session, clock, comma, date, duration, duration_seconds, merge_pause_ranges,
        parse_pause_text, pauses_overlap,
    },
    store::{Row, field},
};
use chrono::{Datelike, NaiveDate};
use std::{collections::BTreeMap, fmt::Write};

pub fn render(
    start: NaiveDate,
    end: NaiveDate,
    title: &str,
    week_target_hours: f64,
    history: &BTreeMap<NaiveDate, Row>,
    state: &Session,
    entries: &[Entry],
) -> Result<String, std::fmt::Error> {
    let mut html = format!(
        concat!(
            "<!doctype html><html lang='de'><meta charset='utf-8'><meta name='viewport' content='width=device-width, initial-scale=1'><title>Arbeitszeit · {0}</title>",
            "<style>body{{font:15px system-ui;color:#19283b;margin:2rem auto;padding:0 1rem;max-width:76rem}}",
            "table{{border-collapse:collapse;width:100%}}td,th{{text-align:left;padding:.45rem;border-bottom:1px solid #cbd6e2;vertical-align:top}}",
            "td{{overflow-wrap:anywhere}}th{{background:#e8f4f3}}h1{{color:#006a54}}.time{{white-space:nowrap;font-variant-numeric:tabular-nums}}",
            ".pause{{display:block}}.warning{{color:#854400}}button{{padding:.45rem .8rem}}",
            "@media print{{button{{display:none}}body{{margin:0;padding:0;font-size:10pt}}tr{{break-inside:avoid}}}}</style>",
            "<h1>Arbeitszeit · {0}</h1><p>{1} bis {2}</p><button onclick='print()'>Drucken / als PDF speichern</button>"
        ),
        escape(title),
        start.format("%d.%m.%Y"),
        end.format("%d.%m.%Y")
    );
    let mut workdays = String::new();
    let mut net_total = 0;
    let mut weekdays = 0;
    let mut missing = 0;
    let mut review = 0;
    for day in start.iter_days().take_while(|day| *day <= end) {
        let weekday = day.weekday().number_from_monday() <= 5;
        weekdays += i64::from(weekday);
        let row = history.get(&day);
        let value = |name| row.map(|row| field(row, name)).unwrap_or_default();
        let live = date(&state.date) == Some(day);
        let (begin, finish, pause_total, net, note) = if live {
            (
                &*state.start_time,
                &*state.end_time,
                duration(state.pause_total()),
                state.net(),
                &*state.note,
            )
        } else {
            (
                value("Start"),
                value("Ende"),
                value("Pause_Gesamt").to_owned(),
                duration_seconds(value("Netto")),
                value("Notiz"),
            )
        };
        let has_time = !begin.is_empty();
        missing += i64::from(weekday && !has_time);
        if !has_time && !entries.iter().any(|entry| date(&entry.datum) == Some(day)) {
            continue;
        }
        let (ranges, rounded) = if live {
            (state.pause_intervals.clone(), false)
        } else {
            parse_pause_text(day, value("Pausen_Zeitraeume"))
        };
        let review_pauses = rounded || pauses_overlap(&ranges);
        review += i64::from(review_pauses);
        if has_time {
            net_total += net;
        }
        let net = if has_time {
            duration(net)
        } else {
            "–".to_owned()
        };
        write!(
            workdays,
            "<tr><td class='time'>{}</td><td class='time'>{}</td><td class='time'>{}</td><td class='time'>{}</td><td class='time'>{}</td><td>",
            day.format("%d.%m.%Y"),
            cell(begin),
            cell(finish),
            if has_time {
                cell(&pause_total)
            } else {
                "–".into()
            },
            net
        )?;
        for pause in merge_pause_ranges(&ranges) {
            let (from, to) = pause.bounds().unwrap();
            let finish = if to.date() > from.date() {
                "24:00:00".into()
            } else {
                clock(to.time())
            };
            write!(
                workdays,
                "<span class='pause'>{}–{} ({})</span>",
                clock(from.time()),
                finish,
                escape(&pause.label)
            )?;
        }
        if review_pauses {
            workdays.push_str("<span class='pause warning'>Pausenangaben prüfen</span>");
        }
        write!(
            workdays,
            "</td><td>{}</td></tr>",
            if has_time {
                escape(note)
            } else {
                "Arbeitszeit fehlt".into()
            }
        )?;
    }

    let expected = (weekdays as f64 * week_target_hours / 5.0 * 3600.0).round() as i64;
    let balance = net_total - expected;
    write!(
        html,
        "<p><strong>Netto {} h</strong> · Kalendersoll {} h · Saldo laut Erfassung {}{} h</p>",
        comma(net_total as f64 / 3600.0),
        comma(expected as f64 / 3600.0),
        if balance < 0 { "−" } else { "+" },
        comma(balance.abs() as f64 / 3600.0)
    )?;
    if missing > 0 {
        if missing == 1 {
            html.push_str("<p class='warning'>1 Werktag ohne erfasste Arbeitszeit. Das Kalendersoll umfasst Montag bis Freitag.</p>");
        } else {
            write!(
                html,
                "<p class='warning'>{missing} Werktage ohne erfasste Arbeitszeit. Das Kalendersoll umfasst Montag bis Freitag.</p>"
            )?;
        }
    }
    if review > 0 {
        html.push_str("<p class='warning'>Markierte Pausenzeiten stammen aus fragmentierten oder überlappenden Einträgen. Die Summen übernehmen die gespeicherten Werte.</p>");
    }
    write!(
        html,
        "<h2>Arbeitstage</h2><table><thead><tr><th>Datum</th><th>Beginn</th><th>Ende</th><th>Pause</th><th>Netto</th><th>Pausenzeiten</th><th>Notiz</th></tr></thead><tbody>{workdays}</tbody></table>"
    )?;

    html.push_str("<h2>Tätigkeiten</h2>");
    let mut activities: Vec<_> = entries
        .iter()
        .filter_map(|entry| {
            date(&entry.datum)
                .filter(|day| *day >= start && *day <= end)
                .map(|day| (day, entry))
        })
        .collect();
    activities.sort_by_key(|(day, entry)| (*day, &entry.erfasst_am));
    if activities.is_empty() {
        html.push_str("<p>Keine Tätigkeiten erfasst.</p>");
    } else {
        html.push_str("<table><thead><tr><th>Datum</th><th>Projekt</th><th>Tätigkeit</th><th>Stunden</th></tr></thead><tbody>");
        for (day, entry) in &activities {
            write!(
                html,
                "<tr><td class='time'>{}</td><td>{}</td><td>{}</td><td class='time'>{}</td></tr>",
                day.format("%d.%m.%Y"),
                escape(&entry.projekt),
                escape(&entry.beschreibung),
                comma(entry.stunden)
            )?;
        }
        let booked: f64 = activities.iter().map(|(_, entry)| entry.stunden).sum();
        write!(
            html,
            "</tbody></table><p><strong>Gebucht {} h</strong></p>",
            comma(booked)
        )?;
    }
    html.push_str("</html>");
    Ok(html)
}

fn cell(value: &str) -> String {
    if value.is_empty() {
        "–".into()
    } else {
        escape(value)
    }
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
