//! Planet info text, parsed from the CSV files carried over from the Unity project.

#[derive(Debug, Clone, PartialEq)]
pub struct PlanetInfo {
    pub name: String,
    pub kind: String,
    pub description: String,
    /// (label, value) pairs in CSV column order.
    pub properties: Vec<(String, String)>,
}

/// Rows of a `;`-separated file, BOM stripped, fields trimmed, blank lines skipped.
/// A field in double quotes may contain `;`, and `""` inside it stands for one `"`.
fn rows(csv: &str) -> impl Iterator<Item = Vec<String>> {
    csv.trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(split_fields)
}

fn split_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' if quoted => quoted = false,
            '"' if field.trim().is_empty() => {
                field.clear();
                quoted = true;
            }
            ';' if !quoted => fields.push(std::mem::take(&mut field).trim().to_string()),
            _ => field.push(c),
        }
    }
    fields.push(field.trim().to_string());
    fields
}

fn clean_value(v: &str) -> String {
    let v = v.trim();
    if v.eq_ignore_ascii_case("null") {
        return "—".to_string();
    }
    let v = v.replace('_', " ");
    power_of_ten(&v).or_else(|| scientific(&v)).unwrap_or(v)
}

/// "147.1 * 10 ^ 6 km" → "147.1 million km"; smaller powers are written out in full.
fn power_of_ten(v: &str) -> Option<String> {
    let (number, rest) = v.split_once(" * 10 ^ ")?;
    let (power, unit) = rest.split_once(' ').unwrap_or((rest, ""));
    let power: i32 = power.trim().parse().ok()?;
    let number = number.trim();
    let x: f64 = number.parse().ok()?;
    let unit = if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    };
    if power == 6 {
        return Some(format!("{} million{unit}", group_thousands(number)));
    }
    let value = x * 10f64.powi(power);
    if (0..6).contains(&power) && value.fract().abs() < 1e-6 {
        return Some(format!("{}{unit}", group_thousands(&format!("{value:.0}"))));
    }
    None
}

/// "0.330E+24 kg" → "3.30 × 10²³ kg", keeping the significant digits as written.
fn scientific(v: &str) -> Option<String> {
    let (mantissa, rest) = v.split_once(['E', 'e'])?;
    let (exp, unit) = rest.split_once(' ').unwrap_or((rest, ""));
    let mut exp: i32 = exp.trim_start_matches('+').parse().ok()?;
    let mantissa = mantissa.trim();
    mantissa.parse::<f64>().ok()?;
    let (int_part, frac_part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{int_part}{frac_part}");
    let lead = digits.find(|c: char| c != '0')?;
    // Position of the decimal point relative to the first significant digit.
    exp += int_part.len() as i32 - lead as i32 - 1;
    let sig = &digits[lead..];
    let normalised = if sig.len() > 1 {
        format!("{}.{}", &sig[..1], &sig[1..])
    } else {
        sig.to_string()
    };
    let unit = if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    };
    Some(format!("{normalised} × 10{}{unit}", superscript(exp)))
}

fn superscript(n: i32) -> String {
    n.to_string()
        .chars()
        .map(|c| match c {
            '-' => '⁻',
            d => ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹']
                [d.to_digit(10).unwrap_or(0) as usize],
        })
        .collect()
}

/// "4471.1" → "4,471.1"
fn group_thousands(number: &str) -> String {
    let (int_part, frac) = match number.split_once('.') {
        Some((i, f)) => (i, format!(".{f}")),
        None => (number, String::new()),
    };
    let mut out = String::new();
    for (i, c) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out + &frac
}

/// Join the properties file (header row = labels) with the descriptions file
/// (name; type; description). Every body in the properties file is returned.
pub fn parse_info(properties_csv: &str, descriptions_csv: &str) -> Vec<PlanetInfo> {
    let mut prop_rows = rows(properties_csv);
    let Some(header) = prop_rows.next() else {
        return Vec::new();
    };
    let descriptions: Vec<Vec<String>> = rows(descriptions_csv).skip(1).collect();

    prop_rows
        .filter(|r| !r[0].is_empty())
        .map(|r| {
            let name = r[0].to_string();
            let desc = descriptions.iter().find(|d| d[0] == name);
            PlanetInfo {
                kind: desc.and_then(|d| d.get(1)).cloned().unwrap_or_default(),
                description: desc
                    .map(|d| d.get(2..).unwrap_or_default().join(";"))
                    .unwrap_or_default(),
                properties: header[1..]
                    .iter()
                    .zip(r[1..].iter())
                    .map(|(label, value)| (label.clone(), clean_value(value)))
                    .collect(),
                name,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powers_of_ten_become_words() {
        assert_eq!(clean_value("  147.1_* 10 ^ 6 km"), "147.1 million km");
        assert_eq!(clean_value("4471.1_* 10 ^ 6 km"), "4,471.1 million km");
        assert_eq!(clean_value(" 363.0_* 10 ^ 3 km"), "363,000 km");
        assert_eq!(clean_value("1391_* 10 ^ 3 km"), "1,391,000 km");
        assert_eq!(clean_value(" 923.4_* 10 ^ 1 km"), "9,234 km");
        assert_eq!(clean_value("2345.6_* 10 ^ 1 km"), "23,456 km");
    }

    #[test]
    fn masses_use_scientific_notation() {
        assert_eq!(clean_value("5.97E+24_kg"), "5.97 × 10²⁴ kg");
        assert_eq!(clean_value("0.330E+24_kg"), "3.30 × 10²³ kg");
        assert_eq!(clean_value("1898E+24_kg"), "1.898 × 10²⁷ kg");
        assert_eq!(clean_value("0.0130E+24_kg"), "1.30 × 10²² kg");
        assert_eq!(clean_value("1.999E+30_kg"), "1.999 × 10³⁰ kg");
        assert_eq!(clean_value("1.06E+16_kg"), "1.06 × 10¹⁶ kg");
    }

    #[test]
    fn other_values_unchanged() {
        assert_eq!(clean_value("29.78_km/s"), "29.78 km/s");
        assert_eq!(clean_value("null"), "—");
        assert_eq!(clean_value(" -89°C /  57°C"), "-89°C /  57°C");
    }

    #[test]
    fn quoted_descriptions_are_unescaped() {
        let info = parse_info(
            "Planet Name;Mass\nVenus;1_kg\n",
            "Name;Type;Desc\nVenus;Rocky;\"In the \"\"habitable zone\"\"; nice\"\n",
        );
        assert_eq!(info[0].description, "In the \"habitable zone\"; nice");
    }

    #[test]
    fn parse_properties_with_bom() {
        let info = parse_info("\u{feff}Planet Name;Mass\nSun;1_kg\n", "");
        assert_eq!(info.len(), 1);
        assert_eq!(info[0].name, "Sun");
        assert_eq!(
            info[0].properties,
            vec![("Mass".to_string(), "1 kg".to_string())]
        );
    }

    #[test]
    fn parse_trims_padded_fields() {
        let info = parse_info(
            " Planet Name ; Mass \n Sun ; 1_kg \n",
            "Planet Name;Type;Desc\n Sun ; Star ; Hot \n",
        );
        assert_eq!(info[0].name, "Sun");
        assert_eq!(info[0].kind, "Star");
        assert_eq!(info[0].description, "Hot");
        assert_eq!(
            info[0].properties,
            vec![("Mass".to_string(), "1 kg".to_string())]
        );
    }

    #[test]
    fn null_values_render_as_dash() {
        let info = parse_info("Planet Name;Periapsis\nSun;null\n", "");
        assert_eq!(info[0].properties[0].1, "—");
    }

    #[test]
    fn real_files_have_all_bodies() {
        let info = parse_info(
            include_str!("../assets/data/PlanetProperties.csv"),
            include_str!("../assets/data/PlanetDescriptions.csv"),
        );
        for name in [
            "Sun", "Mercury", "Venus", "Earth", "Mars", "Jupiter", "Saturn", "Uranus", "Neptune",
            "Pluto",
        ] {
            assert!(info.iter().any(|p| p.name == name), "missing {name}");
        }
        let earth = info.iter().find(|p| p.name == "Earth").unwrap();
        assert!(!earth.description.is_empty());
        assert_eq!(earth.kind, "Rocky Planet");
    }
}
