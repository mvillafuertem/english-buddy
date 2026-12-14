//! The few texts the core writes itself for the learner (offline exercises
//! and their local assessment), in the explanation language. Everything a
//! model writes is already asked for in that language; these were English
//! only, so a Spanish speaker read Spanish explanations next to English
//! instructions. English is the fallback for languages not listed here.

use eb_domain::{FindingCategory, LanguageTag};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    En,
    Es,
    Fr,
    De,
    It,
    PtPt,
    PtBr,
}

fn lang(explain: &LanguageTag) -> Lang {
    match explain.language() {
        "es" => Lang::Es,
        "fr" => Lang::Fr,
        "de" => Lang::De,
        "it" => Lang::It,
        "pt" if explain.to_string().ends_with("-BR") => Lang::PtBr,
        "pt" => Lang::PtPt,
        _ => Lang::En,
    }
}

fn category(l: Lang, c: FindingCategory) -> &'static str {
    use FindingCategory as C;
    match (l, c) {
        (Lang::Es, C::Grammar) => "gramática",
        (Lang::Es, C::Spelling) => "ortografía",
        (Lang::Es, C::Punctuation) => "puntuación",
        (Lang::Es, C::Vocabulary) => "vocabulario",
        (Lang::Es, C::Phrasing) => "expresión",
        (Lang::Es, C::Register) => "registro",
        (Lang::Es, C::Variant) => "variante",
        (Lang::Es, C::Translation) => "traducción",
        (Lang::Fr, C::Grammar) => "grammaire",
        (Lang::Fr, C::Spelling) => "orthographe",
        (Lang::Fr, C::Punctuation) => "ponctuation",
        (Lang::Fr, C::Vocabulary) => "vocabulaire",
        (Lang::Fr, C::Phrasing) => "formulation",
        (Lang::Fr, C::Register) => "registre",
        (Lang::Fr, C::Variant) => "variante",
        (Lang::Fr, C::Translation) => "traduction",
        (Lang::De, C::Grammar) => "Grammatik",
        (Lang::De, C::Spelling) => "Rechtschreibung",
        (Lang::De, C::Punctuation) => "Zeichensetzung",
        (Lang::De, C::Vocabulary) => "Wortschatz",
        (Lang::De, C::Phrasing) => "Formulierung",
        (Lang::De, C::Register) => "Stilebene",
        (Lang::De, C::Variant) => "Sprachvariante",
        (Lang::De, C::Translation) => "Übersetzung",
        (Lang::It, C::Grammar) => "grammatica",
        (Lang::It, C::Spelling) => "ortografia",
        (Lang::It, C::Punctuation) => "punteggiatura",
        (Lang::It, C::Vocabulary) => "lessico",
        (Lang::It, C::Phrasing) => "formulazione",
        (Lang::It, C::Register) => "registro",
        (Lang::It, C::Variant) => "variante",
        (Lang::It, C::Translation) => "traduzione",
        (Lang::PtPt | Lang::PtBr, C::Grammar) => "gramática",
        (Lang::PtPt | Lang::PtBr, C::Spelling) => "ortografia",
        (Lang::PtPt | Lang::PtBr, C::Punctuation) => "pontuação",
        (Lang::PtPt | Lang::PtBr, C::Vocabulary) => "vocabulário",
        (Lang::PtPt | Lang::PtBr, C::Phrasing) => "formulação",
        (Lang::PtPt, C::Register) => "registo",
        (Lang::PtBr, C::Register) => "registro",
        (Lang::PtPt | Lang::PtBr, C::Variant) => "variante",
        (Lang::PtPt | Lang::PtBr, C::Translation) => "tradução",
        (Lang::En, c) => c.as_str(),
    }
}

/// Instructions for an offline rewriting exercise. `mistakes` is how many
/// recorded mistakes the sentence holds (1 when only the fragment is known).
pub(crate) fn offline_instructions(
    explain: &LanguageTag,
    cat: FindingCategory,
    mistakes: usize,
) -> String {
    let l = lang(explain);
    let c = category(l, cat);
    if mistakes <= 1 {
        return match l {
            Lang::En => format!(
                "Rewrite this sentence correctly. It contains a {c} mistake you have made before."
            ),
            Lang::Es => format!(
                "Reescribe esta frase correctamente. Contiene un error de {c} que ya has cometido antes."
            ),
            Lang::Fr => format!(
                "Réécris cette phrase correctement. Elle contient une erreur de {c} que tu as déjà faite."
            ),
            Lang::De => format!(
                "Schreibe diesen Satz korrekt neu. Er enthält einen Fehler ({c}), den du schon einmal gemacht hast."
            ),
            Lang::It => format!(
                "Riscrivi correttamente questa frase. Contiene un errore di {c} che hai già fatto."
            ),
            Lang::PtPt => format!(
                "Reescreve esta frase corretamente. Contém um erro de {c} que já cometeste antes."
            ),
            Lang::PtBr => format!(
                "Reescreva esta frase corretamente. Ela contém um erro de {c} que você já cometeu antes."
            ),
        };
    }
    let n = mistakes;
    match l {
        Lang::En => format!(
            "Rewrite this sentence correctly. You wrote it with {n} mistakes, including a {c} mistake you have made before."
        ),
        Lang::Es => format!(
            "Reescribe esta frase correctamente. La escribiste con {n} errores, entre ellos uno de {c} que ya has cometido antes."
        ),
        Lang::Fr => format!(
            "Réécris cette phrase correctement. Tu l'as écrite avec {n} erreurs, dont une erreur de {c} que tu as déjà faite."
        ),
        Lang::De => format!(
            "Schreibe diesen Satz korrekt neu. Du hast ihn mit {n} Fehlern geschrieben, darunter einen Fehler ({c}), den du schon einmal gemacht hast."
        ),
        Lang::It => format!(
            "Riscrivi correttamente questa frase. L'hai scritta con {n} errori, tra cui un errore di {c} che hai già fatto."
        ),
        Lang::PtPt => format!(
            "Reescreve esta frase corretamente. Escreveste-a com {n} erros, incluindo um erro de {c} que já cometeste antes."
        ),
        Lang::PtBr => format!(
            "Reescreva esta frase corretamente. Você a escreveu com {n} erros, incluindo um erro de {c} que já cometeu antes."
        ),
    }
}

/// The summary of a local (offline) assessment.
pub(crate) fn offline_summary(explain: &LanguageTag, score: u8, reference: &str) -> String {
    let l = lang(explain);
    let r = reference;
    match (l, score) {
        (Lang::En, 100) => "Correct: your answer matches the expected sentence.".to_owned(),
        (Lang::Es, 100) => "Correcto: tu respuesta coincide con la frase esperada.".to_owned(),
        (Lang::Fr, 100) => "Correct : ta réponse correspond à la phrase attendue.".to_owned(),
        (Lang::De, 100) => "Richtig: Deine Antwort entspricht dem erwarteten Satz.".to_owned(),
        (Lang::It, 100) => "Corretto: la tua risposta corrisponde alla frase attesa.".to_owned(),
        (Lang::PtPt, 100) => "Correto: a tua resposta corresponde à frase esperada.".to_owned(),
        (Lang::PtBr, 100) => "Correto: sua resposta corresponde à frase esperada.".to_owned(),
        (Lang::En, s) if s >= eb_learning::MASTERY_SCORE => {
            format!("Nearly there ({s}/100). Compare with the expected sentence: \"{r}\".")
        }
        (Lang::Es, s) if s >= eb_learning::MASTERY_SCORE => {
            format!("Casi ({s}/100). Compárala con la frase esperada: «{r}».")
        }
        (Lang::Fr, s) if s >= eb_learning::MASTERY_SCORE => {
            format!("Presque ({s}/100). Compare avec la phrase attendue : « {r} ».")
        }
        (Lang::De, s) if s >= eb_learning::MASTERY_SCORE => {
            format!("Fast ({s}/100). Vergleiche mit dem erwarteten Satz: „{r}“.")
        }
        (Lang::It, s) if s >= eb_learning::MASTERY_SCORE => {
            format!("Quasi ({s}/100). Confrontala con la frase attesa: «{r}».")
        }
        (Lang::PtPt, s) if s >= eb_learning::MASTERY_SCORE => {
            format!("Quase ({s}/100). Compara com a frase esperada: «{r}».")
        }
        (Lang::PtBr, s) if s >= eb_learning::MASTERY_SCORE => {
            format!("Quase ({s}/100). Compare com a frase esperada: “{r}”.")
        }
        (Lang::En, s) => {
            format!("Not quite ({s}/100). Compare with the expected sentence: \"{r}\".")
        }
        (Lang::Es, s) => format!("Todavía no ({s}/100). Compárala con la frase esperada: «{r}»."),
        (Lang::Fr, s) => {
            format!("Pas tout à fait ({s}/100). Compare avec la phrase attendue : « {r} ».")
        }
        (Lang::De, s) => {
            format!("Noch nicht ganz ({s}/100). Vergleiche mit dem erwarteten Satz: „{r}“.")
        }
        (Lang::It, s) => format!("Non proprio ({s}/100). Confrontala con la frase attesa: «{r}»."),
        (Lang::PtPt, s) => format!("Ainda não ({s}/100). Compara com a frase esperada: «{r}»."),
        (Lang::PtBr, s) => format!("Ainda não ({s}/100). Compare com a frase esperada: “{r}”."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(s: &str) -> LanguageTag {
        s.parse().unwrap()
    }

    #[test]
    fn instructions_follow_the_explanation_language() {
        // g i v e n
        let cases = [
            (
                "es-ES",
                "Reescribe esta frase correctamente. Contiene un error de gramática",
            ),
            ("fr-FR", "Réécris cette phrase"),
            ("de-DE", "Fehler (Grammatik)"),
            ("it-IT", "errore di grammatica"),
            ("pt-PT", "já cometeste"),
            ("pt-BR", "você já cometeu"),
            ("ja-JP", "It contains a grammar mistake"),
        ];
        for (explain, expected) in cases {
            // w h e n
            let text = offline_instructions(&tag(explain), FindingCategory::Grammar, 1);
            // t h e n
            assert!(text.contains(expected), "{explain}: {text}");
        }
    }

    #[test]
    fn several_mistakes_are_counted() {
        // g i v e n
        let es = tag("es-ES");
        // w h e n
        let text = offline_instructions(&es, FindingCategory::Spelling, 3);
        // t h e n
        assert!(text.contains("con 3 errores"), "{text}");
        assert!(text.contains("ortografía"), "{text}");
    }

    #[test]
    fn summaries_cover_every_score_band() {
        // g i v e n
        let es = tag("es-ES");
        // w h e n
        let right = offline_summary(&es, 100, "x");
        let nearly = offline_summary(&es, 95, "I went.");
        let wrong = offline_summary(&es, 40, "I went.");
        // t h e n
        assert!(right.starts_with("Correcto"));
        assert_eq!(
            nearly,
            "Casi (95/100). Compárala con la frase esperada: «I went.»."
        );
        assert!(wrong.starts_with("Todavía no (40/100)"));
    }
}
