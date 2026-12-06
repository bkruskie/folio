//! Chemistry and units: the shared examples (also read by the editor's tests), that every
//! expansion is LaTeX the exporter reads, and the unit check.

use serde_json::Value;

const FIXTURE: &str = include_str!("fixtures/sci-expand.json");

#[test]
fn expansions_match_the_shared_examples_and_export() {
    let mut v: Value = serde_json::from_str(FIXTURE).expect("fixture");
    // FOLIO_WRITE_FIXTURE=1 writes the current expansions into the file, to review in the diff.
    if std::env::var_os("FOLIO_WRITE_FIXTURE").is_some() {
        for case in v["cases"].as_array_mut().expect("cases") {
            if case["error"].as_bool() != Some(true) {
                let out =
                    math::expand(case["in"].as_str().expect("in")).unwrap_or_else(|e| format!("ERROR {e}"));
                case["out"] = Value::String(out);
            }
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sci-expand.json");
        std::fs::write(path, serde_json::to_string_pretty(&v).expect("json") + "\n").expect("write");
        return;
    }
    let mut wrong = Vec::new();
    for case in v["cases"].as_array().expect("cases") {
        let input = case["in"].as_str().expect("in");
        let got = math::expand(input);
        if case["error"].as_bool() == Some(true) {
            if got.is_ok() {
                wrong.push(format!("{input}: expected an error, got {got:?}"));
            }
            continue;
        }
        let want = case["out"].as_str().unwrap_or("<missing>");
        match got {
            Ok(g) if g == want => {
                // Every expansion is LaTeX the exporter can write in all three forms.
                if let Err(e) = math::parse(input) {
                    wrong.push(format!("{input}: expands but does not export: {e}"));
                }
            }
            other => wrong.push(format!("{input}\n   want {want}\n   got  {other:?}")),
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn chemistry_exports_as_upright_symbols_with_scripts() {
    let m = math::mathml(
        &math::parse(r"\ce{SO4^2-}").expect("parse"),
        r"\ce{SO4^2-}",
        false,
    );
    assert!(
        m.contains("<mi mathvariant=\"normal\">S</mi>") || m.contains(">S<"),
        "{m}"
    );
    assert!(m.contains("<msubsup>") || m.contains("<msup>"), "{m}");
    let o = math::omml(&math::parse(r"\ce{2H2 + O2 -> 2H2O}").expect("parse"));
    assert!(o.contains("⟶"), "{o}");
}

#[test]
fn units_carry_their_dimensions() {
    let u = math::units::unit("kg.m/s^2").expect("unit");
    assert_eq!(math::units::dim_text(&u.dim.expect("dim")), "kg·m·s⁻²");
    let n = math::units::unit(r"\newton").expect("unit");
    assert_eq!(n.dim, u.dim, "N = kg m s^-2");
    let j = math::units::unit(r"\kilo\joule\per\mole").expect("unit");
    assert_eq!(math::units::dim_text(&j.dim.expect("dim")), "kg·m²·s⁻²·mol⁻¹");
    let jk = math::units::unit("J/(kg K)").expect("unit");
    assert_eq!(math::units::dim_text(&jk.dim.expect("dim")), "m²·s⁻²·K⁻¹");
    assert!(math::units::unit("furlong")
        .expect("unknown symbols print")
        .dim
        .is_none());
}

#[test]
fn the_unit_check_flags_sums_and_equalities_of_different_dimensions() {
    use math::units::check;
    // Mass plus length.
    let i = check(r"\SI{5}{kg} + \SI{3}{m}");
    assert_eq!(i.len(), 1, "{i:?}");
    assert_eq!((i[0].a_dim.as_str(), i[0].b_dim.as_str()), ("kg", "m"));
    assert_eq!(i[0].a, r"\SI{5}{kg}");
    // Same dimension, different units: fine (no conversion is judged).
    assert!(check(r"\SI{3}{m} + \SI{20}{cm} = \SI{3.2}{m}").is_empty());
    // A product of quantities: force = mass × acceleration.
    assert!(check(r"\SI{12}{N} = \SI{3}{kg} \times \SI{4}{m/s^2}").is_empty());
    assert!(check(r"\SI{12}{N} = \frac{\SI{24}{J}}{\SI{2}{m}}").is_empty());
    let w = check(r"\SI{12}{N} = \SI{3}{kg} \times \SI{4}{m/s}");
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].b_dim, "kg·m·s⁻¹");
    // A number without a unit added to a quantity.
    let n = check(r"\SI{5}{m} + 2");
    assert_eq!(n.len(), 1);
    assert_eq!(n[0].b_dim, "");
    // Symbols are not judged.
    assert!(check(r"F = m a").is_empty());
    assert!(check(r"v = \SI{3}{m/s} + a t").is_empty());
    assert!(check(r"x = 2 + 3").is_empty());
    // Powers and \si after a number.
    assert!(check(r"A = (\SI{2}{m})^2 = 4\,\si{m^2}").is_empty());
    assert_eq!(check(r"A = (\SI{2}{m})^2 = 4\,\si{m^3}").len(), 1);
    // Aligned rows continue the chain.
    assert_eq!(
        check(r"\begin{aligned} E &= \SI{3}{J} \\ &= \SI{3}{W} \end{aligned}").len(),
        1
    );
}

/// Every tile of the Equation tab's galleries (ui/src/app/chrome/equationGallery.json) is LaTeX
/// the exporter writes to Word, PDF and the web.
#[test]
fn every_gallery_tile_exports() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../ui/src/app/chrome/equationGallery.json"
    );
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("gallery")).expect("json");
    let mut groups: Vec<&Value> = v["structures"].as_array().expect("structures").iter().collect();
    groups.extend([&v["common"], &v["chemistry"], &v["units"]]);
    let mut n = 0;
    let mut wrong = Vec::new();
    for g in groups {
        for tex in std::iter::once(&g["icon"]).chain(
            g["entries"]
                .as_array()
                .expect("entries")
                .iter()
                .map(|e| &e["tex"]),
        ) {
            let tex = tex.as_str().expect("tex");
            n += 1;
            if let Err(e) = math::parse(tex) {
                wrong.push(format!("{tex}: {e}"));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    assert!(n > 100, "{n} tiles");
}
