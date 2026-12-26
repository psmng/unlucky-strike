//! 간지 and 띠 of a year, for the 음력 달력 and almanac pages.

use serde::Serialize;

const STEMS: [&str; 10] = ["갑", "을", "병", "정", "무", "기", "경", "신", "임", "계"];
const BRANCHES: [&str; 12] = ["자", "축", "인", "묘", "진", "사", "오", "미", "신", "유", "술", "해"];
const ANIMALS: [&str; 12] = ["쥐", "소", "호랑이", "토끼", "용", "뱀", "말", "양", "원숭이", "닭", "개", "돼지"];
const COLORS: [&str; 5] = ["푸른", "붉은", "누런", "흰", "검은"];

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Ganji {
    /// 경오
    pub name: String,
    /// 말
    pub animal: &'static str,
    /// 흰 말띠
    pub label: String,
}

/// 간지 and 띠 of a year (the year starts at 입춘, around February 4).
pub fn ganji(year: i32) -> Ganji {
    let i = (year - 4).rem_euclid(60) as usize;
    let animal = ANIMALS[i % 12];
    Ganji { name: format!("{}{}", STEMS[i % 10], BRANCHES[i % 12]), animal, label: format!("{} {animal}띠", COLORS[(i % 10) / 2]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ganji_and_ddi() {
        assert_eq!(ganji(1984).name, "갑자");
        assert_eq!(ganji(1990).label, "흰 말띠");
        assert_eq!(ganji(2026).label, "붉은 말띠");
        assert_eq!(ganji(2019).label, "누런 돼지띠");
        assert_eq!(ganji(1965).name, "을사");
    }
}
