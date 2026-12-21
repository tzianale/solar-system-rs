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
fn rows(csv: &str) -> impl Iterator<Item = Vec<&str>> {
    csv.trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split(';').map(str::trim).collect())
}

fn clean_value(v: &str) -> String {
    if v.eq_ignore_ascii_case("null") {
        "—".to_string()
    } else {
        v.replace('_', " ")
    }
}

/// Join the properties file (header row = labels) with the descriptions file
/// (name; type; description). Every body in the properties file is returned.
pub fn parse_info(properties_csv: &str, descriptions_csv: &str) -> Vec<PlanetInfo> {
    let mut prop_rows = rows(properties_csv);
    let Some(header) = prop_rows.next() else {
        return Vec::new();
    };
    let descriptions: Vec<Vec<&str>> = rows(descriptions_csv).skip(1).collect();

    prop_rows
        .filter(|r| !r[0].is_empty())
        .map(|r| {
            let name = r[0].to_string();
            let desc = descriptions.iter().find(|d| d[0] == name);
            PlanetInfo {
                kind: desc
                    .and_then(|d| d.get(1))
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                description: desc
                    .map(|d| d.get(2..).unwrap_or_default().join(";"))
                    .unwrap_or_default(),
                properties: header[1..]
                    .iter()
                    .zip(r[1..].iter())
                    .map(|(label, value)| (label.to_string(), clean_value(value)))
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
