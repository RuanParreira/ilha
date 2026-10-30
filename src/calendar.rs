//! Grade do mês para o mini calendário.

use chrono::{Datelike, Months, NaiveDate};

pub const MONTHS: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];
/// Semana começando no domingo, como nos calendários brasileiros.
pub const WEEKDAYS: [&str; 7] = ["D", "S", "T", "Q", "Q", "S", "S"];

const WEEKDAY_NAMES: [&str; 7] = [
    "domingo",
    "segunda-feira",
    "terça-feira",
    "quarta-feira",
    "quinta-feira",
    "sexta-feira",
    "sábado",
];

/// Nome do dia da semana.
pub fn weekday_name(day: NaiveDate) -> &'static str {
    WEEKDAY_NAMES[day.weekday().num_days_from_sunday() as usize]
}

/// Mês abreviado, em minúsculas: "out".
pub fn short_month(day: NaiveDate) -> String {
    MONTHS[day.month0() as usize].chars().take(3).collect()
}

/// Primeiro dia do mês `offset` meses depois do de `today`.
pub fn month_start(today: NaiveDate, offset: i32) -> NaiveDate {
    let first = today.with_day(1).expect("dia 1 sempre existe");
    let shift = Months::new(offset.unsigned_abs());
    if offset >= 0 {
        first + shift
    } else {
        first - shift
    }
}

/// Sempre 6 semanas (42 dias, domingo a sábado), para a altura da ilha não
/// mudar entre meses. Dias de fora do mês completam o início e o fim.
pub fn grid(month_start: NaiveDate) -> [[NaiveDate; 7]; 6] {
    let lead = month_start.weekday().num_days_from_sunday();
    let first = month_start - chrono::Days::new(u64::from(lead));
    std::array::from_fn(|week| {
        std::array::from_fn(|day| first + chrono::Days::new((week * 7 + day) as u64))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn grid_starts_on_sunday_before_the_first() {
        // 1º de outubro de 2026 é quinta-feira.
        let g = grid(d(2026, 10, 1));
        assert_eq!(g[0][0], d(2026, 9, 27));
        assert_eq!(g[0][4], d(2026, 10, 1));
        assert_eq!(g[5][6], d(2026, 11, 7));
    }

    #[test]
    fn month_starting_on_sunday_has_no_lead() {
        // 1º de fevereiro de 2026 é domingo.
        assert_eq!(grid(d(2026, 2, 1))[0][0], d(2026, 2, 1));
    }

    #[test]
    fn month_offset_crosses_years() {
        let today = d(2026, 10, 28);
        assert_eq!(month_start(today, 0), d(2026, 10, 1));
        assert_eq!(month_start(today, 3), d(2027, 1, 1));
        assert_eq!(month_start(today, -10), d(2025, 12, 1));
    }
}
