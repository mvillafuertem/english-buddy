//! Plain-text renderings shared by the CLI and every adapter, so wording and
//! disclosure (where text goes, AT-020) are identical everywhere.

use std::fmt::Write as _;

use eb_domain::{
    Assessment, ConceptStats, Confidence, Decision, Exercise, Finding, LanguageProgress,
    ModeLayers, TransformMode, TransformOutcome,
};
use eb_providers::CapabilityRow;

use crate::engine::Engine;
use crate::settings::{level_name, mode_name, source_name};

pub fn status(engine: &Engine, layers: &ModeLayers) -> String {
    let p = engine.profile();
    let l = &p.languages;
    let info = engine.provider_info();
    let (mode, source) = p.effective_mode(layers);
    let mut s = String::new();
    let _ = writeln!(s, "English Buddy {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        s,
        "Mode:            {} · {}",
        mode_name(mode),
        source_name(source)
    );
    let _ = writeln!(s, "Writing target:  {}", l.writing_target.english_name());
    let _ = writeln!(s, "Explanations in: {}", l.explanation.english_name());
    let _ = writeln!(s, "Interface:       {}", l.ui);
    let _ = writeln!(
        s,
        "Input:           {}",
        match &l.input {
            eb_domain::InputLanguage::Auto => "detected automatically".to_owned(),
            eb_domain::InputLanguage::Fixed(t) => t.to_string(),
        }
    );
    if l.learning.is_empty() {
        let _ = writeln!(s, "Learning:        none");
    }
    for lang in &l.learning {
        let _ = writeln!(
            s,
            "Learning:        {} · assistance {}{}",
            lang.tag.english_name(),
            level_name(lang.assistance),
            if lang.paused { " · paused" } else { "" }
        );
    }
    let _ = writeln!(
        s,
        "Context:         {}",
        p.active_context()
            .map_or("general writing".to_owned(), |c| format!(
                "{} ({})",
                c.name, c.id
            ))
    );
    let _ = writeln!(
        s,
        "Provider:        {} · {} · {}",
        format!("{:?}", info.kind).to_lowercase(),
        info.model,
        info.destination
    );
    let _ = writeln!(
        s,
        "Data leaves this device: {}",
        if info.remote {
            "yes — prompt text is sent to the provider above when transforming"
        } else {
            "no"
        }
    );
    let _ = writeln!(s, "Local data:      {}", engine.dir().display());
    let _ = writeln!(
        s,
        "History:         {} · kept {} days",
        if p.privacy.store_text {
            "prompt text stored"
        } else {
            "no prompt text stored"
        },
        p.privacy.retention_days
    );
    let _ = write!(
        s,
        "Telemetry:       none (English Buddy has no telemetry or analytics)"
    );
    if !engine.profile_saved() {
        let _ = write!(
            s,
            "\n\nUsing starter settings. Run `ebuddy init` or `/buddy set …` to choose your languages."
        );
    }
    s
}

/// `/buddy mode` with no value: the mode in force and every level, most
/// specific first, each with where it is changed (ADR-0003).
pub fn mode(engine: &Engine, layers: &ModeLayers) -> String {
    let p = engine.profile();
    let (mode, source) = p.effective_mode(layers);
    let project = layers
        .project
        .as_ref()
        .and_then(|root| p.project_modes.get(root).copied());
    let level = |m: Option<TransformMode>| m.map_or("not set", short_mode);
    let mut s = String::new();
    let _ = writeln!(
        s,
        "Mode in force:  {} · {}",
        mode_name(mode),
        source_name(source)
    );
    let _ = writeln!(s);
    let _ = writeln!(
        s,
        "Session:        {} (/buddy mode <mode>)",
        level(layers.session)
    );
    let _ = writeln!(
        s,
        "Project:        {} (/buddy mode <mode> --project)",
        level(project)
    );
    let _ = writeln!(
        s,
        "User:           {} (/config → English Buddy → Mode)",
        level(layers.user)
    );
    let _ = write!(
        s,
        "English Buddy:  {} (/buddy set mode <mode>)",
        short_mode(p.mode)
    );
    s
}

fn short_mode(m: TransformMode) -> &'static str {
    match m {
        TransformMode::Auto => "auto",
        TransformMode::Review => "review",
        TransformMode::Off => "off",
    }
}

pub fn outcome(o: Option<&TransformOutcome>) -> String {
    let Some(o) = o else {
        return "No prompt has been processed yet.".to_owned();
    };
    let mut s = String::new();
    let lang = o
        .detection
        .language
        .as_ref()
        .map_or("unknown".to_owned(), |l| l.to_string());
    let headline = match &o.decision {
        Decision::Rewritten => format!("Rewritten ({lang} → {})", o.target),
        Decision::Unchanged => format!("No changes needed ({lang} → {})", o.target),
        Decision::OriginalKept { reason } => format!("Original kept: {reason}"),
        Decision::Skipped { reason } => format!("Skipped: {reason}"),
    };
    let _ = writeln!(s, "{headline}");
    if o.detection.uncertain || o.detection.mixed {
        let _ = writeln!(
            s,
            "Language detection was {} (confidence {:.0}%); nothing was recorded for learning.",
            if o.detection.mixed {
                "mixed"
            } else {
                "uncertain"
            },
            o.detection.confidence * 100.0
        );
    }
    if o.original.is_empty() {
        let _ = writeln!(s, "\n(Prompt text is not stored: store_text is off.)");
    } else {
        let _ = writeln!(s, "\nOriginal:\n{}", indent(&o.original));
        let sent_rewrite = matches!(o.decision, Decision::Rewritten);
        let proposal = if sent_rewrite {
            Some(&o.submit)
        } else {
            o.proposed.as_ref()
        };
        if let Some(p) = proposal.filter(|p| **p != o.original) {
            let label = if sent_rewrite {
                "Sent to the assistant"
            } else {
                "Proposed (not sent)"
            };
            let _ = writeln!(s, "\n{label}:\n{}", indent(p));
            // A word diff between two languages is noise: show it only for
            // corrections within the same language.
            let translated = o
                .detection
                .language
                .as_ref()
                .is_some_and(|l| !l.same_language(&o.target));
            if !translated {
                let _ = writeln!(
                    s,
                    "\nDiff ([-removed-] {{+added+}}):\n{}",
                    indent(&eb_text::diff::render_inline(&o.diff))
                );
            }
        }
    }
    let _ = write!(s, "\n{}", findings(&o.findings));
    if let Some(p) = &o.provider {
        let _ = write!(
            s,
            "\n\nProcessed by {} ({}) at {}{}.",
            format!("{:?}", p.kind).to_lowercase(),
            p.model,
            p.destination,
            if p.remote {
                " — the text left this device"
            } else {
                " — nothing left this device"
            }
        );
    }
    s
}

pub fn findings(list: &[Finding]) -> String {
    if list.is_empty() {
        return "No corrections to explain.".to_owned();
    }
    let mut s = String::from("Corrections:\n");
    for (i, f) in list.iter().enumerate() {
        let _ = writeln!(
            s,
            "{}. [{}, {}] \"{}\" → \"{}\"\n   {}{}",
            i + 1,
            f.category.as_str(),
            severity(f),
            f.original,
            f.corrected,
            f.explanation,
            f.example
                .as_deref()
                .map(|e| format!("\n   e.g. {e}"))
                .unwrap_or_default()
        );
    }
    s.trim_end().to_owned()
}

fn severity(f: &Finding) -> &'static str {
    match f.severity {
        eb_domain::Severity::Error => "error",
        eb_domain::Severity::Unnatural => "unnatural",
        eb_domain::Severity::Style => "style",
    }
}

pub fn progress(list: &[LanguageProgress]) -> String {
    if list.is_empty() {
        return "No learning languages configured. Add one with /buddy set learn <tag>.".to_owned();
    }
    let mut s = String::new();
    for p in list {
        let _ = writeln!(s, "{}", p.language.english_name());
        let _ = writeln!(
            s,
            "  Writing observed: {} words in {} prompts",
            p.words_observed, p.prompts_observed
        );
        match p.estimated_level {
            Some(level) => {
                let _ = writeln!(
                    s,
                    "  Rough level: {level:?} (a heuristic from your error rate, not a CEFR test)"
                );
            }
            None => {
                let _ = writeln!(s, "  {}", p.note);
            }
        }
        for skill in &p.skills {
            let rate = skill
                .errors_per_100_words
                .map_or("—".to_owned(), |r| format!("{r:.1} per 100 words"));
            let _ = writeln!(
                s,
                "  {:<12} {:<22} confidence {}",
                skill.category.as_str(),
                rate,
                confidence(skill.confidence)
            );
        }
        if !p.top_concepts.is_empty() {
            let _ = writeln!(s, "  Recurring:");
            for c in &p.top_concepts {
                let _ = writeln!(
                    s,
                    "    {} ×{} — e.g. \"{}\" → \"{}\"",
                    c.concept, c.count, c.last_original, c.last_corrected
                );
            }
        }
        let _ = writeln!(s, "  Reviews due: {}", p.due_reviews);
        if let (Some(level), Some(reason)) = (p.recommended_assistance, &p.recommendation_reason) {
            let _ = writeln!(
                s,
                "  Suggestion: switch to {} assistance — {reason} (/buddy set assistance {} {})",
                level_name(level),
                p.language,
                level_name(level)
            );
        }
        s.push('\n');
    }
    s.trim_end().to_owned()
}

fn confidence(c: Confidence) -> &'static str {
    match c {
        Confidence::Insufficient => "insufficient",
        Confidence::Low => "low",
        Confidence::Medium => "medium",
        Confidence::High => "high",
    }
}

pub fn explain(items: &[ConceptStats]) -> String {
    if items.is_empty() {
        return "No recurring mistakes recorded yet.".to_owned();
    }
    let mut s = String::from("Your most frequent recent mistakes:\n");
    for (i, c) in items.iter().enumerate() {
        let _ = writeln!(
            s,
            "{}. {} ({}, {}) ×{}\n   \"{}\" → \"{}\"\n   {}",
            i + 1,
            c.concept,
            c.language,
            c.category.as_str(),
            c.count,
            c.last_original,
            c.last_corrected,
            c.explanation
        );
    }
    s.trim_end().to_owned()
}

pub fn capabilities(rows: &[CapabilityRow]) -> String {
    let mut s =
        String::from("language  translation   correction    explanation   local rules  offline\n");
    for r in rows {
        let _ = writeln!(
            s,
            "{:<9} {:<13} {:<13} {:<13} {:<12} {}",
            r.language.to_string(),
            format!("{:?}", r.translation).to_lowercase(),
            format!("{:?}", r.correction).to_lowercase(),
            format!("{:?}", r.explanation).to_lowercase(),
            if r.local_variant_rules { "yes" } else { "no" },
            if r.offline { "yes" } else { "no" }
        );
        let _ = writeln!(s, "          {}", r.notes);
    }
    s.trim_end().to_owned()
}

pub fn exercise(e: &Exercise) -> String {
    let mut s = format!(
        "Exercise #{} · {} · {}{}\n\n{}",
        e.id,
        e.language.english_name(),
        format!("{:?}", e.kind).to_lowercase(),
        if e.generated_by == "local" {
            " · built from your own mistakes, offline"
        } else {
            ""
        },
        e.instructions
    );
    if let Some(m) = &e.material {
        let _ = write!(s, "\n\n{}", indent(m));
    }
    s
}

pub fn assessment(a: &Assessment) -> String {
    let mut s = format!("Score: {}/100\n{}", a.score, a.summary);
    if !a.findings.is_empty() {
        let _ = write!(s, "\n\n{}", findings(&a.findings));
    }
    if !a.mastered.is_empty() {
        let _ = write!(s, "\n\nWell done on: {}", a.mastered.join(", "));
    }
    s
}

fn indent(text: &str) -> String {
    text.lines()
        .map(|l| format!("    {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}
