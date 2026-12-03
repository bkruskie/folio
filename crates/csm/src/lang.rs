//! The language of reports Folio writes (ADR-0062): the citation verification report, the
//! statement of AI use, the project (provenance) report and the instructor report. Headings and
//! Folio's own fixed phrases are translated; everything that came from the student or from a
//! source (titles, quotations, notes, names) is never translated and is passed through as it is.
//!
//! The English text is the key, as in gettext: a phrase is looked up whole, or matched against a
//! template whose `{}` holes take the values (`"Statement of AI use — {}"`). The Spanish template
//! may reorder the values with `{0}`, `{1}`. A phrase with no translation stays in English, so a
//! report is never missing a sentence; `untranslated` lets tests list what is left.

/// A language Folio can write reports in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReportLang {
    #[default]
    En,
    Es,
}

impl ReportLang {
    /// From a BCP 47 tag as the window sends it (`es`, `es-MX`, `en-GB`); anything Folio does
    /// not write reports in is English.
    pub fn from_tag(tag: &str) -> Self {
        let base = tag.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        match base.as_str() {
            "es" => Self::Es,
            _ => Self::En,
        }
    }

    /// The tag written into an HTML report's `lang` attribute.
    pub fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }

    fn table(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::En => &[],
            Self::Es => ES,
        }
    }

    /// A fixed phrase in this language (the English when there is no translation).
    pub fn tr(self, en: &'static str) -> &'static str {
        self.table()
            .iter()
            .find(|(k, _)| *k == en)
            .map(|(_, v)| *v)
            .unwrap_or(en)
    }

    /// A template filled with values: `fill("Citation check: {}", &[name])`.
    pub fn fill(self, en: &'static str, values: &[&str]) -> String {
        put(self.tr(en), values)
    }

    /// Translate a sentence Folio wrote in English: whole, or by a template whose holes are
    /// taken from the sentence. Text that matches nothing is returned unchanged.
    pub fn translate(self, s: &str) -> String {
        if self == Self::En {
            return s.to_string();
        }
        for (en, out) in self.table() {
            if !en.contains("{}") {
                if *en == s {
                    return (*out).to_string();
                }
            } else if let Some(values) = captures(en, s) {
                let v: Vec<&str> = values.iter().map(String::as_str).collect();
                return put(out, &v);
            }
        }
        s.to_string()
    }

    /// Whether `translate` has a translation for this sentence (for tests).
    pub fn untranslated(self, s: &str) -> bool {
        self != Self::En && self.translate(s) == s && s.chars().any(|c| c.is_ascii_alphabetic())
    }
}

/// Put values into `{}` (in order) or `{0}`, `{1}` (by position).
fn put(template: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut next = 0;
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('}') {
            Some(j) if after[..j].chars().all(|c| c.is_ascii_digit()) => {
                let at = if j == 0 {
                    next += 1;
                    next - 1
                } else {
                    after[..j].parse().unwrap_or(usize::MAX)
                };
                out.push_str(values.get(at).copied().unwrap_or(""));
                rest = &after[j + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The values of `s` in the holes of an English template, if it matches.
fn captures(template: &str, s: &str) -> Option<Vec<String>> {
    let pieces: Vec<&str> = template.split("{}").collect();
    let first = pieces.first()?;
    let mut rest = s.strip_prefix(first)?;
    let mut values = Vec::new();
    for (i, p) in pieces.iter().enumerate().skip(1) {
        let last = i == pieces.len() - 1;
        if last {
            let v = rest.strip_suffix(p)?;
            values.push(v.to_string());
            rest = "";
        } else if p.is_empty() {
            return None;
        } else {
            let at = rest.find(p)?;
            values.push(rest[..at].to_string());
            rest = &rest[at + p.len()..];
        }
    }
    rest.is_empty().then_some(values)
}

/// Spanish, in a neutral academic register. Keys are Folio's English exactly as written.
const ES: &[(&str, &str)] = &[
    // The statement of AI use.
    ("Statement of AI use — {}", "Declaración de uso de IA — {}"),
    ("No AI sessions recorded. Folio recorded no use of its assistant in this project.", "No hay sesiones de IA registradas. Folio no registró ningún uso de su asistente en este proyecto."),
    ("Models", "Modelos"),
    ("{} AI session(s) recorded; the model details were not recorded.", "{} sesión(es) de IA registradas; no se registraron los datos del modelo."),
    ("{} AI session(s) recorded; the model details were not recorded in this project.", "{} sesión(es) de IA registradas; en este proyecto no se registraron los datos del modelo."),
    ("Model", "Modelo"),
    ("Version", "Versión"),
    ("Runtime", "Motor"),
    ("Sessions", "Sesiones"),
    ("Sessions: {} ({} in which no model answered, for example because it was not running)", "Sesiones: {} ({} en las que ningún modelo respondió, por ejemplo porque no estaba en ejecución)"),
    ("Sessions: {}", "Sesiones: {}"),
    ("Exchanges with a model: {} ({} more request(s) got no answer: the model could not be reached)", "Intercambios con un modelo: {} ({} solicitud(es) más no obtuvieron respuesta: no se pudo acceder al modelo)"),
    ("Exchanges with a model: {}", "Intercambios con un modelo: {}"),
    ("Inference time (measured by Folio around each request): not reported", "Tiempo de inferencia (medido por Folio en cada solicitud): no informado"),
    ("Inference time (measured by Folio around each request): {}", "Tiempo de inferencia (medido por Folio en cada solicitud): {}"),
    ("Tokens in: not reported", "Tokens de entrada: no informados"),
    ("Tokens out: not reported", "Tokens de salida: no informados"),
    ("Tokens in: {} (reported for every exchange)", "Tokens de entrada: {} (informados en todos los intercambios)"),
    ("Tokens out: {} (reported for every exchange)", "Tokens de salida: {} (informados en todos los intercambios)"),
    ("Tokens in: {} reported by {} of {} exchange(s); the other {} did not report it", "Tokens de entrada: {} informados por {} de {} intercambio(s); los otros {} no los informaron"),
    ("Tokens out: {} reported by {} of {} exchange(s); the other {} did not report it", "Tokens de salida: {} informados por {} de {} intercambio(s); los otros {} no los informaron"),
    ("{} session(s) include exchanges whose runtime reported no token counts. Those tokens are not reported, not zero: the totals above count only what was reported and are not estimates.", "{} sesión(es) incluyen intercambios cuyo motor no informó del número de tokens. Esos tokens no están informados, no son cero: los totales anteriores solo cuentan lo informado y no son estimaciones."),
    ("Kinds of help", "Tipos de ayuda"),
    ("Not recorded.", "No registrado."),
    ("Glass Screen: model readings of figures", "Glass Screen: lecturas de figuras hechas por modelos"),
    ("No figure was read by a vision model.", "Ningún modelo de visión leyó una figura."),
    ("When", "Cuándo"),
    ("Figure", "Figura"),
    ("Tokens in / out", "Tokens de entrada / salida"),
    ("A model's reading of a figure is kept as a suggestion beside what Folio read in the figure and the student's own description. It is never used as a fact, and it can never become a statistic.", "La lectura que hace un modelo de una figura se conserva como sugerencia, junto a lo que Folio leyó en la figura y a la descripción del propio estudiante. Nunca se usa como un hecho y nunca puede convertirse en un dato estadístico."),
    ("Suggestions and what the student did with them", "Sugerencias y lo que el estudiante hizo con ellas"),
    ("No text suggestions recorded.", "No hay sugerencias de texto registradas."),
    ("Suggestions made by the assistant: {}", "Sugerencias hechas por el asistente: {}"),
    ("Accepted in full: {}", "Aceptadas por completo: {}"),
    ("Partly accepted (the student kept part): {}", "Aceptadas en parte (el estudiante conservó una parte): {}"),
    ("Changed by the student after accepting: {}", "Modificadas por el estudiante después de aceptarlas: {}"),
    ("Rejected: {}", "Rechazadas: {}"),
    ("Put into the paper: {}", "Incorporadas al trabajo: {}"),
    ("No decision recorded: {}", "Sin decisión registrada: {}"),
    ("No AI-suggested text was recorded as incorporated into the paper.", "No se registró ningún texto sugerido por la IA como incorporado al trabajo."),
    ("AI-suggested text was incorporated into {} passage(s); the student later revised {} of them.", "Se incorporó texto sugerido por la IA en {} pasaje(s); el estudiante revisó después {} de ellos."),
    ("Limits of this record", "Límites de este registro"),
    // Limits and the record's footer.
    ("Folio records activity inside Folio only. Work done in other programs is not seen.", "Folio solo registra la actividad dentro de Folio. No ve el trabajo hecho en otros programas."),
    ("Recording was never paused.", "La grabación nunca se pausó."),
    ("Recording was paused {} time(s), {} in total; activity during pauses was not recorded.", "La grabación se pausó {} vez/veces, {} en total; la actividad durante las pausas no se registró."),
    ("Paused {} for {} (reason given: {}).", "En pausa el {} durante {} (motivo indicado: {})."),
    ("Paused {} for {}.", "En pausa el {} durante {}."),
    ("{} recorded change(s) contain text pasted from outside Folio; its origin is what the student declared or unknown.", "{} cambio(s) registrados contienen texto pegado desde fuera de Folio; su origen es el que declaró el estudiante o se desconoce."),
    ("{} recorded change(s) have an unclassified origin.", "{} cambio(s) registrados tienen un origen sin clasificar."),
    ("The student deleted {} AI session(s); their content is gone, the fact is kept.", "El estudiante eliminó {} sesión(es) de IA; su contenido ya no existe, pero se conserva el hecho."),
    ("Record: {} events, intact. Fingerprint {}. {} This report was written by Folio from recorded events only; it is not a certification of authorship.", "Registro: {} eventos, intacto. Huella {}. {} Folio escribió este informe solo a partir de eventos registrados; no es una certificación de autoría."),
    ("Record: {} events; its chain is intact, but {} Fingerprint {}.", "Registro: {} eventos; su cadena está intacta, pero {} Huella {}."),
    ("Record: altered at event {}. Figures after that point cannot be relied on. Fingerprint {}.", "Registro: alterado en el evento {}. No se puede confiar en las cifras posteriores a ese punto. Huella {}."),
    // The project report.
    ("How this project was made — {}", "Cómo se hizo este proyecto — {}"),
    ("How the work proceeded", "Cómo avanzó el trabajo"),
    ("No milestones recorded yet.", "Aún no hay hitos registrados."),
    ("{} — {} (found in the record){}", "{} — {} (encontrado en el registro){}"),
    ("{} — {} (marked by the student){}", "{} — {} (marcado por el estudiante){}"),
    ("Research", "Investigación"),
    ("Files imported: {}; sources registered: {}.", "Archivos importados: {}; fuentes registradas: {}."),
    ("Evidence kept: none.", "Evidencias conservadas: ninguna."),
    ("Evidence kept: {}.", "Evidencias conservadas: {}."),
    ("Evidence rejected: {} (kept with the reasons given).", "Evidencias rechazadas: {} (se conservan con los motivos indicados)."),
    ("Sources by use", "Fuentes según su uso"),
    ("File", "Archivo"),
    ("Opened", "Abierta"),
    ("Pages viewed", "Páginas vistas"),
    ("Evidence", "Evidencias"),
    ("Claims resting on it", "Afirmaciones que se apoyan en ella"),
    ("Set aside", "Descartada"),
    ("How the argument developed", "Cómo se desarrolló la argumentación"),
    ("Claims: none.", "Afirmaciones: ninguna."),
    ("Claims: {} ({}).", "Afirmaciones: {} ({})."),
    ("Claims resting on accepted evidence with nothing missing: {}.", "Afirmaciones apoyadas en evidencias aceptadas sin que falte nada: {}."),
    ("Contested claims (an accepted challenge is listed): {}.", "Afirmaciones objetadas (figura una objeción aceptada): {}."),
    ("Claims still showing gaps: {}.", "Afirmaciones que aún muestran carencias: {}."),
    ("Claims withdrawn by the student: {}.", "Afirmaciones retiradas por el estudiante: {}."),
    ("Positions recorded by the student", "Posturas registradas por el estudiante"),
    ("The student recorded no position snapshots.", "El estudiante no registró ninguna instantánea de su postura."),
    ("Writing", "Escritura"),
    ("No writing has been recorded in Folio's editor for this project.", "No se ha registrado escritura en el editor de Folio para este proyecto."),
    ("{} save(s) of the paper and {} recorded passage change(s). The history of any passage can be traced from the paper.", "{} guardado(s) del trabajo y {} cambio(s) de pasaje registrados. El historial de cualquier pasaje puede rastrearse desde el trabajo."),
    ("AI use", "Uso de IA"),
    ("No AI sessions recorded.", "No hay sesiones de IA registradas."),
    ("{} AI session(s). AI-suggested text incorporated into {} passage(s), {} later revised by the student. See the statement of AI use for detail.", "{} sesión(es) de IA. Texto sugerido por la IA incorporado en {} pasaje(s), {} revisados después por el estudiante. Véase la declaración de uso de IA para más detalle."),
    ("What the student recorded learning", "Lo que el estudiante registró haber aprendido"),
    ("Concepts in the student's own words: {}", "Conceptos con las propias palabras del estudiante: {}"),
    ("Reflections: {}; misconceptions corrected: {}.", "Reflexiones: {}; errores de comprensión corregidos: {}."),
    ("Self-checks written: {} (self-checks, not grades).", "Autoevaluaciones escritas: {} (autoevaluaciones, no notas)."),
    ("Questions: {} open, {} answered, {} dropped.", "Preguntas: {} abiertas, {} respondidas, {} descartadas."),
    ("Recorded activity", "Actividad registrada"),
    ("Active time recorded: {} over {} session(s) (gaps longer than {} are not counted).", "Tiempo activo registrado: {} en {} sesión(es) (no se cuentan las pausas de más de {})."),
    ("First and last recorded activity: {} and {}.", "Primera y última actividad registradas: {} y {}."),
    ("Time is a record of activity, not a measure of effort or ability.", "El tiempo es un registro de actividad, no una medida del esfuerzo ni de la capacidad."),
    ("not reported", "no informado"),
    ("under 1 min", "menos de 1 min"),
    // Sections other parts of Folio add to the reports.
    ("Computed outputs and proof checks", "Resultados calculados y comprobaciones de demostraciones"),
    ("Code suggested by the assistant, run or checked", "Código sugerido por el asistente, ejecutado o comprobado"),
    ("Kind", "Tipo"),
    ("Code (SHA-256)", "Código (SHA-256)"),
    ("Interpreter", "Intérprete"),
    ("Result", "Resultado"),
    ("Outputs", "Resultados"),
    ("Code came from", "Origen del código"),
    ("Network", "Red"),
    ("AI use by person", "Uso de IA por persona"),
    ("Contributions by person", "Contribuciones por persona"),
    ("Counted from the record: each recorded event belongs to the person whose Folio recorded it (an assistant's events to the person who started that session). These are counts of recorded actions, not shares of the work or of the thinking, and not a judgement of who wrote what.", "Contado a partir del registro: cada evento registrado pertenece a la persona cuyo Folio lo registró (los del asistente, a quien inició esa sesión). Son recuentos de acciones registradas, no reparto del trabajo ni de las ideas, ni un juicio sobre quién escribió qué."),
    ("Person", "Persona"),
    ("Key", "Clave"),
    ("AI sessions started", "Sesiones de IA iniciadas"),
    ("AI events in their sessions and decisions", "Eventos de IA en sus sesiones y decisiones"),
    ("Passages written or changed", "Pasajes escritos o modificados"),
    ("AI sessions", "Sesiones de IA"),
    ("Code runs", "Ejecuciones de código"),
    ("Recorded events by area", "Eventos registrados por área"),
    ("First and last", "Primero y último"),
    ("Hand-offs", "Entregas"),
    ("The project was not passed between members.", "El proyecto no pasó de un miembro a otro."),
    ("Key changes", "Cambios de clave"),
    ("Members who left", "Miembros que se fueron"),
    ("Their recorded work stays under their name; hand-offs they make afterwards are refused.", "Su trabajo registrado sigue a su nombre; se rechazan las entregas que hagan después."),
    ("Combined copies", "Copias combinadas"),
    ("Two copies changed at the same time were combined: both records are kept whole, and the student chose each passage changed in both.", "Se combinaron dos copias que cambiaron a la vez: se conservan enteros los dos registros y el estudiante eligió cada pasaje cambiado en ambas."),
    ("Learning review (included by the student)", "Revisión del aprendizaje (incluida por el estudiante)"),
    ("The student's own learning record and Folio's counts from it. A learning aid, not a grade or a measure of mastery.", "El registro de aprendizaje del propio estudiante y los recuentos que Folio hace de él. Una ayuda para aprender, no una nota ni una medida del dominio."),
    ("The student's reflections", "Las reflexiones del estudiante"),
    ("No reflections written.", "No se escribieron reflexiones."),
    ("Originality check — {}", "Revisión de originalidad — {}"),
    ("What the record shows", "Lo que muestra el registro"),
    ("Words", "Palabras"),
    ("Share of the paper", "Proporción del trabajo"),
    ("Matches", "Coincidencias"),
    ("By source", "Por fuente"),
    ("File or paper", "Archivo o trabajo"),
    ("Words matched", "Palabras coincidentes"),
    ("To review", "Por revisar"),
    ("Also to check", "También por comprobar"),
    ("How matches are found", "Cómo se encuentran las coincidencias"),
    ("What these numbers are not", "Lo que no son estas cifras"),
    // The citation verification report.
    ("Citation check: {}", "Revisión de citas: {}"),
    ("{} citations checked in {}. {} with all six steps done; {} waiting for your relevance decision; {} problem(s) to fix.", "{} citas revisadas en {}. {} con los seis pasos hechos; {} pendientes de tu decisión sobre la pertinencia; {} problema(s) por resolver."),
    ("\u{2713} done \u{00B7} ! needs attention or a fix \u{00B7} \u{25CB} waiting. Steps: 1 source identified, 2 metadata verified, 3 evidence extracted, 4 evidence linked to a claim, 5 relevance reviewed (yours alone), 6 formatting validated.", "\u{2713} hecho \u{00B7} ! requiere atención o una corrección \u{00B7} \u{25CB} pendiente. Pasos: 1 fuente identificada, 2 metadatos verificados, 3 evidencia extraída, 4 evidencia vinculada a una afirmación, 5 pertinencia revisada (solo tuya), 6 formato validado."),
    ("Steps: 1 source identified, 2 metadata verified, 3 evidence extracted, 4 evidence linked to a claim, 5 relevance reviewed (the student's decision alone), 6 formatting validated. This reports the check as it stands; it is not a certificate.", "Pasos: 1 fuente identificada, 2 metadatos verificados, 3 evidencia extraída, 4 evidencia vinculada a una afirmación, 5 pertinencia revisada (decisión exclusiva del estudiante), 6 formato validado. Este informe recoge la revisión tal como está; no es un certificado."),
    ("What to fix", "Qué corregir"),
    ("Problem", "Problema"),
    ("Attention", "Atención"),
    ("Fix:", "Corrección:"),
    ("Citations", "Citas"),
    ("Claim or citation", "Afirmación o cita"),
    ("Cited as", "Citada como"),
    ("Steps", "Pasos"),
    ("Details", "Detalles"),
    ("(citation in the paper)", "(cita en el trabajo)"),
    ("Citation", "Cita"),
    ("References", "Referencias"),
    ("missing: {}", "falta: {}"),
    ("No citations recorded.", "No hay citas registradas."),
    ("No references listed.", "No hay referencias en la lista."),
    (" — cited as {}", " — citada como {}"),
    ("done", "hecho"),
    ("needs attention", "requiere atención"),
    ("problem", "problema"),
    ("waiting", "pendiente"),
    // The instructor report.
    ("Instructor report", "Informe para docentes"),
    ("Instructor report: {}", "Informe para docentes: {}"),
    ("Made by Folio on {}", "Generado por Folio el {}"),
    ("Contents", "Contenido"),
    ("1. The paper, as exported", "1. El trabajo, tal como se exportó"),
    ("2. Citation check: every citation's six steps and the references", "2. Revisión de citas: los seis pasos de cada cita y las referencias"),
    ("3. Statement of AI use", "3. Declaración de uso de IA"),
    ("4. How this project was made: the process record", "4. Cómo se hizo este proyecto: el registro del proceso"),
    ("About this report", "Sobre este informe"),
    ("Every part was written by Folio from what it recorded while the student worked; no model wrote any of it. It shows what was recorded, and says so where something was not. It is not a verdict on who wrote the paper and does not try to detect AI by writing style.", "Folio escribió cada parte a partir de lo que registró mientras el estudiante trabajaba; ningún modelo escribió nada de él. Muestra lo que se registró y lo indica cuando algo no se registró. No es un veredicto sobre quién escribió el trabajo ni intenta detectar la IA por el estilo de escritura."),
    ("Folio record fingerprint: {}", "Huella del registro de Folio: {}"),
    ("Record fingerprint: {}. This is the last entry of the project's hash-chained record when the report was made; it is printed at the foot of every page. {}", "Huella del registro: {}. Es la última entrada del registro encadenado del proyecto cuando se generó el informe; se imprime al pie de cada página. {}"),
    ("The record's chain checked out when the report was made.", "La cadena del registro era correcta cuando se generó el informe."),
    ("The record's chain did NOT check out when the report was made: an entry is missing or was changed.", "La cadena del registro NO era correcta cuando se generó el informe: falta una entrada o se modificó."),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_choose_the_language() {
        assert_eq!(ReportLang::from_tag("es-MX"), ReportLang::Es);
        assert_eq!(ReportLang::from_tag("es"), ReportLang::Es);
        assert_eq!(ReportLang::from_tag("en-GB"), ReportLang::En);
        assert_eq!(ReportLang::from_tag("qps-ploc"), ReportLang::En);
        assert_eq!(ReportLang::from_tag(""), ReportLang::En);
    }

    #[test]
    fn phrases_templates_and_values() {
        let es = ReportLang::Es;
        assert_eq!(es.tr("Limits of this record"), "Límites de este registro");
        assert_eq!(es.tr("Not a phrase Folio knows"), "Not a phrase Folio knows");
        assert_eq!(
            es.fill("Citation check: {}", &["Who Decides?"]),
            "Revisión de citas: Who Decides?"
        );
        // The student's title is a value: never translated, even when it looks like a phrase.
        assert_eq!(
            es.translate("Statement of AI use — Research"),
            "Declaración de uso de IA — Research"
        );
        assert_eq!(es.translate("Accepted in full: 3"), "Aceptadas por completo: 3");
        assert_eq!(
            es.translate("Questions: 2 open, 1 answered, 0 dropped."),
            "Preguntas: 2 abiertas, 1 respondidas, 0 descartadas."
        );
        assert_eq!(ReportLang::En.translate("Models"), "Models");
        assert!(es.untranslated("Something new"));
        assert!(!es.untranslated("Models"));
        assert_eq!(put("{1} then {0}", &["a", "b"]), "b then a");
        assert_eq!(put("{} and {}", &["a", "b"]), "a and b");
    }

    #[test]
    fn every_spanish_template_has_the_english_holes() {
        for (en, es) in ES {
            let holes = en.matches("{}").count();
            let used =
                es.matches("{}").count() + (0..holes).filter(|i| es.contains(&format!("{{{i}}}"))).count();
            assert_eq!(holes, used, "{en}");
            assert_ne!(en, es, "not translated: {en}");
        }
    }
}
