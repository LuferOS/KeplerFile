use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::models::{
    CategoryDefinition, CombinedPipeline, DateCriterion, DateFormatOption, EvaluationContext,
    FileSnapshot, OrganizationMode, OrganizationSettings, TopicFallbackStrategy, WatchedFolder,
};
use crate::safety::validate_windows_filename_str;
use crate::template::civil_date_from_unix;

const STOPWORDS: &[&str] = &[
    "a",
    "acerca",
    "al",
    "algo",
    "algun",
    "alguna",
    "algunas",
    "alguno",
    "algunos",
    "all",
    "also",
    "am",
    "an",
    "and",
    "ante",
    "antes",
    "any",
    "aqui",
    "are",
    "archivo",
    "as",
    "asi",
    "at",
    "aun",
    "aunque",
    "bajo",
    "be",
    "because",
    "been",
    "before",
    "being",
    "between",
    "bien",
    "borrador",
    "both",
    "but",
    "by",
    "cada",
    "can",
    "captura",
    "casi",
    "como",
    "con",
    "contra",
    "copia",
    "copy",
    "could",
    "cual",
    "cuales",
    "cuando",
    "data",
    "date",
    "datos",
    "de",
    "del",
    "desde",
    "despues",
    "did",
    "do",
    "doc",
    "document",
    "documento",
    "documentos",
    "does",
    "doing",
    "donde",
    "dos",
    "download",
    "downloads",
    "draft",
    "dsc",
    "durante",
    "each",
    "el",
    "ella",
    "ellas",
    "ello",
    "ellos",
    "en",
    "entre",
    "era",
    "eramos",
    "eran",
    "eras",
    "eres",
    "es",
    "esa",
    "esas",
    "ese",
    "eso",
    "esos",
    "esta",
    "estaba",
    "estaban",
    "estado",
    "estamos",
    "estan",
    "estar",
    "estas",
    "este",
    "esto",
    "estos",
    "estoy",
    "etc",
    "fecha",
    "file",
    "files",
    "final",
    "for",
    "from",
    "fue",
    "fueron",
    "fui",
    "fuimos",
    "further",
    "ha",
    "haber",
    "habia",
    "habian",
    "hace",
    "hacen",
    "hacer",
    "hacia",
    "had",
    "has",
    "hasta",
    "have",
    "having",
    "hay",
    "he",
    "her",
    "here",
    "hers",
    "herself",
    "him",
    "himself",
    "his",
    "how",
    "hubo",
    "image",
    "imagen",
    "imagenes",
    "img",
    "in",
    "into",
    "is",
    "it",
    "its",
    "itself",
    "just",
    "la",
    "las",
    "le",
    "les",
    "lo",
    "los",
    "mas",
    "may",
    "me",
    "mi",
    "mia",
    "mias",
    "mientras",
    "mio",
    "mios",
    "mis",
    "mismo",
    "more",
    "most",
    "mucho",
    "muy",
    "my",
    "myself",
    "nada",
    "new",
    "ni",
    "no",
    "nor",
    "nos",
    "nosotros",
    "not",
    "nota",
    "notas",
    "note",
    "notes",
    "now",
    "nueva",
    "nuevo",
    "nuestro",
    "o",
    "of",
    "off",
    "on",
    "once",
    "only",
    "or",
    "other",
    "otra",
    "otras",
    "otro",
    "otros",
    "our",
    "ours",
    "ourselves",
    "out",
    "over",
    "own",
    "page",
    "pages",
    "pag",
    "pagina",
    "paginas",
    "para",
    "pdf",
    "pero",
    "pic",
    "picture",
    "poco",
    "podemos",
    "poder",
    "por",
    "porque",
    "primera",
    "primero",
    "puede",
    "pueden",
    "que",
    "quien",
    "quienes",
    "same",
    "scan",
    "screenshot",
    "se",
    "sea",
    "sean",
    "segun",
    "ser",
    "sera",
    "she",
    "should",
    "si",
    "sido",
    "siempre",
    "sin",
    "sobre",
    "sois",
    "solo",
    "some",
    "somos",
    "son",
    "soy",
    "su",
    "such",
    "sus",
    "suya",
    "suyas",
    "suyo",
    "suyos",
    "tambien",
    "tan",
    "tanto",
    "te",
    "tenia",
    "tengo",
    "test",
    "text",
    "texto",
    "than",
    "that",
    "the",
    "their",
    "theirs",
    "them",
    "themselves",
    "then",
    "there",
    "these",
    "they",
    "this",
    "those",
    "through",
    "ti",
    "tiene",
    "tienen",
    "tipo",
    "titulo",
    "to",
    "todo",
    "todos",
    "too",
    "tras",
    "tu",
    "tus",
    "tuya",
    "tuyo",
    "un",
    "una",
    "unas",
    "under",
    "uno",
    "unos",
    "until",
    "untitled",
    "up",
    "uso",
    "usted",
    "ustedes",
    "ver",
    "version",
    "very",
    "vez",
    "vosotros",
    "vuestra",
    "vuestro",
    "was",
    "we",
    "were",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "whom",
    "why",
    "will",
    "with",
    "would",
    "ya",
    "yo",
    "you",
    "your",
    "yours",
    "yourself",
    "yourselves",
];

#[derive(Debug, Clone)]
pub struct EffectiveOrganization<'a> {
    pub mode: OrganizationMode,
    pub combined_pipeline: CombinedPipeline,
    pub enable_content_scan: bool,
    pub max_content_scan_mb: u32,
    pub date_format: DateFormatOption,
    pub date_criterion: DateCriterion,
    pub min_topic_group_size: usize,
    pub topic_fallback: TopicFallbackStrategy,
    pub categories: &'a [CategoryDefinition],
}

impl<'a> EffectiveOrganization<'a> {
    pub fn resolve(settings: &'a OrganizationSettings, folder: &WatchedFolder) -> Self {
        match &folder.organization_override {
            Some(ov) => Self {
                mode: ov.mode,
                combined_pipeline: ov.combined_pipeline.unwrap_or(settings.combined_pipeline),
                enable_content_scan: settings.enable_content_scan,
                max_content_scan_mb: settings.max_content_scan_mb,
                date_format: ov.date_format.unwrap_or(settings.date_format),
                date_criterion: ov.date_criterion.unwrap_or(settings.date_criterion),
                min_topic_group_size: ov
                    .min_topic_group_size
                    .unwrap_or(settings.min_topic_group_size),
                topic_fallback: ov.topic_fallback.unwrap_or(settings.topic_fallback),
                categories: &settings.categories,
            },
            None => Self {
                mode: settings.mode,
                combined_pipeline: settings.combined_pipeline,
                enable_content_scan: settings.enable_content_scan,
                max_content_scan_mb: settings.max_content_scan_mb,
                date_format: settings.date_format,
                date_criterion: settings.date_criterion,
                min_topic_group_size: settings.min_topic_group_size,
                topic_fallback: settings.topic_fallback,
                categories: &settings.categories,
            },
        }
    }

    pub fn uses_topic_clustering(&self) -> bool {
        match self.mode {
            OrganizationMode::ByTopicCluster => true,
            OrganizationMode::Combined => matches!(
                self.combined_pipeline,
                CombinedPipeline::ManualThenTopic
                    | CombinedPipeline::TopicThenDate
                    | CombinedPipeline::ManualThenTopicDate
            ),
            _ => false,
        }
    }

    pub fn runs_manual_rules(&self) -> bool {
        match self.mode {
            OrganizationMode::ManualRules => true,
            OrganizationMode::Combined => matches!(
                self.combined_pipeline,
                CombinedPipeline::ManualThenCategory
                    | CombinedPipeline::ManualThenDate
                    | CombinedPipeline::ManualThenTopic
                    | CombinedPipeline::ManualThenCategoryDate
                    | CombinedPipeline::ManualThenTopicDate
                    | CombinedPipeline::ManualThenAi
            ),
            _ => false,
        }
    }

    pub fn uses_smart_phase(&self) -> bool {
        match self.mode {
            OrganizationMode::ManualRules | OrganizationMode::AiOrganized => false,
            OrganizationMode::Combined => {
                !matches!(self.combined_pipeline, CombinedPipeline::ManualThenAi)
            }
            _ => true,
        }
    }

    pub fn uses_ai(&self) -> bool {
        match self.mode {
            OrganizationMode::AiOrganized => true,
            OrganizationMode::Combined => {
                matches!(self.combined_pipeline, CombinedPipeline::ManualThenAi)
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SmartDecision {
    pub rule_id: String,
    pub rule_name: String,
    pub reason_label: String,
    pub relative_subpath: PathBuf,
}

pub fn build_smart_plan(
    eligible_files: &[&FileSnapshot],
    org: &EffectiveOrganization<'_>,
    context: EvaluationContext,
) -> HashMap<PathBuf, SmartDecision> {
    let mut decisions = HashMap::new();
    if !org.uses_smart_phase() || eligible_files.is_empty() {
        return decisions;
    }

    enum SmartStage {
        Category,
        Date,
        Topic,
        CategoryThenDate,
        TopicThenDate,
    }

    let stage = match org.mode {
        OrganizationMode::ManualRules | OrganizationMode::AiOrganized => return decisions,
        OrganizationMode::ByCategory => SmartStage::Category,
        OrganizationMode::ByDate => SmartStage::Date,
        OrganizationMode::ByTopicCluster => SmartStage::Topic,
        OrganizationMode::Combined => match org.combined_pipeline {
            CombinedPipeline::ManualThenCategory => SmartStage::Category,
            CombinedPipeline::ManualThenDate => SmartStage::Date,
            CombinedPipeline::ManualThenTopic => SmartStage::Topic,
            CombinedPipeline::CategoryThenDate | CombinedPipeline::ManualThenCategoryDate => {
                SmartStage::CategoryThenDate
            }
            CombinedPipeline::TopicThenDate | CombinedPipeline::ManualThenTopicDate => {
                SmartStage::TopicThenDate
            }
            CombinedPipeline::ManualThenAi => return decisions,
        },
    };

    let topic_map = match stage {
        SmartStage::Topic | SmartStage::TopicThenDate => cluster_topics(eligible_files, org),
        _ => HashMap::new(),
    };

    for file in eligible_files {
        let decision = match stage {
            SmartStage::Category => plan_category_decision(file, org.categories),
            SmartStage::Date => Some(plan_date_decision(file, org, context)),
            SmartStage::CategoryThenDate => {
                if let Some(cat) = plan_category_decision(file, org.categories) {
                    let date = plan_date_decision(file, org, context);
                    let mut combined_subpath = cat.relative_subpath.clone();
                    combined_subpath.push(&date.relative_subpath);
                    Some(SmartDecision {
                        rule_id: format!(
                            "smart:category_date:{}",
                            cat.rule_id.trim_start_matches("smart:category:")
                        ),
                        rule_name: "Organización por categoría y fecha".to_owned(),
                        reason_label: format!("{} • {}", cat.reason_label, date.reason_label),
                        relative_subpath: combined_subpath,
                    })
                } else {
                    Some(plan_date_decision(file, org, context))
                }
            }
            SmartStage::Topic => plan_topic_or_fallback(file, &topic_map, org, context, false),
            SmartStage::TopicThenDate => {
                plan_topic_or_fallback(file, &topic_map, org, context, true)
            }
        };

        if let Some(smart) = decision {
            decisions.insert(file.path.clone(), smart);
        }
    }

    decisions
}

fn plan_topic_or_fallback(
    file: &FileSnapshot,
    topic_map: &HashMap<PathBuf, TopicAssignment>,
    org: &EffectiveOrganization<'_>,
    context: EvaluationContext,
    append_date: bool,
) -> Option<SmartDecision> {
    if let Some(topic) = topic_map.get(&file.path) {
        if append_date {
            let date = plan_date_decision(file, org, context);
            let mut subpath = PathBuf::from(&topic.folder_name);
            subpath.push(&date.relative_subpath);
            return Some(SmartDecision {
                rule_id: format!("smart:topic_date:{}", topic.slug),
                rule_name: "Agrupación por tema y fecha".to_owned(),
                reason_label: format!("Tema: {} • {}", topic.folder_name, date.reason_label),
                relative_subpath: subpath,
            });
        }
        return Some(SmartDecision {
            rule_id: format!("smart:topic:{}", topic.slug),
            rule_name: "Agrupación por tema".to_owned(),
            reason_label: format!("Tema: {}", topic.folder_name),
            relative_subpath: PathBuf::from(&topic.folder_name),
        });
    }

    match org.topic_fallback {
        TopicFallbackStrategy::LeaveUntouched => None,
        TopicFallbackStrategy::FallbackCategory => {
            let cat = plan_category_decision(file, org.categories)?;
            if append_date {
                let date = plan_date_decision(file, org, context);
                let mut subpath = cat.relative_subpath.clone();
                subpath.push(&date.relative_subpath);
                Some(SmartDecision {
                    rule_id: format!(
                        "smart:category_date:{}",
                        cat.rule_id.trim_start_matches("smart:category:")
                    ),
                    rule_name: "Organización por categoría y fecha".to_owned(),
                    reason_label: format!("{} • {}", cat.reason_label, date.reason_label),
                    relative_subpath: subpath,
                })
            } else {
                Some(cat)
            }
        }
        TopicFallbackStrategy::FallbackDate => Some(plan_date_decision(file, org, context)),
    }
}

fn plan_category_decision(
    file: &FileSnapshot,
    categories: &[CategoryDefinition],
) -> Option<SmartDecision> {
    let cat = classify_by_category(file, categories)?;
    let folder = sanitize_folder_segment(&cat.folder_name, "Categoría");
    Some(SmartDecision {
        rule_id: format!("smart:category:{}", cat.id),
        rule_name: "Organización por categoría".to_owned(),
        reason_label: format!("Categoría: {}", cat.name),
        relative_subpath: PathBuf::from(folder),
    })
}

fn plan_date_decision(
    file: &FileSnapshot,
    org: &EffectiveOrganization<'_>,
    context: EvaluationContext,
) -> SmartDecision {
    let ts = match org.date_criterion {
        DateCriterion::Created => {
            if file.created_unix_secs > 0 {
                file.created_unix_secs
            } else if file.modified_unix_secs > 0 {
                file.modified_unix_secs
            } else {
                context.now_unix_secs
            }
        }
        DateCriterion::Modified => {
            if file.modified_unix_secs > 0 {
                file.modified_unix_secs
            } else {
                context.now_unix_secs
            }
        }
    };

    let parts = civil_date_from_unix(ts, context.utc_offset_secs);
    let mut subpath = PathBuf::new();
    let label = match org.date_format {
        DateFormatOption::Year => {
            let y = format!("{:04}", parts.year);
            subpath.push(&y);
            format!("Fecha: {y}")
        }
        DateFormatOption::YearMonth => {
            let ym = format!("{:04}-{:02}", parts.year, parts.month);
            subpath.push(&ym);
            format!("Fecha: {ym}")
        }
        DateFormatOption::YearSlashMonth => {
            let y = format!("{:04}", parts.year);
            let m = format!("{:02}", parts.month);
            subpath.push(&y);
            subpath.push(&m);
            format!("Fecha: {y}/{m}")
        }
        DateFormatOption::YearSlashMonthSlashDay => {
            let y = format!("{:04}", parts.year);
            let m = format!("{:02}", parts.month);
            let d = format!("{:02}", parts.day);
            subpath.push(&y);
            subpath.push(&m);
            subpath.push(&d);
            format!("Fecha: {y}/{m}/{d}")
        }
    };

    SmartDecision {
        rule_id: "smart:date".to_owned(),
        rule_name: "Organización por fecha".to_owned(),
        reason_label: label,
        relative_subpath: subpath,
    }
}

pub fn classify_by_category<'a>(
    file: &FileSnapshot,
    categories: &'a [CategoryDefinition],
) -> Option<&'a CategoryDefinition> {
    let ext_lower = file
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.trim().trim_start_matches('.').to_lowercase());

    let stem_text = file
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem_folded = fold_text(&stem_text);
    let stem_tokens: Vec<String> = extract_tokens(&stem_text);

    let content_folded = file.content_preview.as_deref().map(fold_text);
    let content_counts = file
        .content_preview
        .as_deref()
        .map(count_folded_tokens)
        .unwrap_or_default();

    let mut best: Option<(&CategoryDefinition, i64)> = None;

    for cat in categories {
        if !cat.enabled {
            continue;
        }
        let mut score: i64 = 0;

        if let Some(ref ext) = ext_lower {
            if cat.extensions.iter().any(|candidate| {
                candidate
                    .trim()
                    .trim_start_matches('.')
                    .eq_ignore_ascii_case(ext)
            }) {
                score += 6;
            }
        }

        for kw in &cat.keywords {
            let folded_kw = fold_text(kw);
            if folded_kw.is_empty() {
                continue;
            }

            if folded_kw.contains(' ') {
                if stem_folded.contains(&folded_kw) {
                    score += 10;
                }
                if let Some(ref content_str) = content_folded {
                    if content_str.contains(&folded_kw) {
                        score += 8;
                    }
                }
            } else {
                if stem_tokens
                    .iter()
                    .any(|t| keyword_token_matches(t, &folded_kw))
                {
                    score += 10;
                }
                let content_hits: usize = content_counts
                    .iter()
                    .filter(|(t, _)| keyword_token_matches(t, &folded_kw))
                    .map(|(_, count)| *count)
                    .sum();
                if content_hits > 0 {
                    let bonus = (content_hits.min(3).saturating_sub(1) as i64) * 2;
                    score += 8 + bonus;
                }
            }
        }

        if score > 0 {
            let replace = match best {
                None => true,
                Some((_, best_score)) => score > best_score,
            };
            if replace {
                best = Some((cat, score));
            }
        }
    }

    best.map(|(cat, _)| cat)
}

#[derive(Debug, Clone)]
struct TopicAssignment {
    slug: String,
    folder_name: String,
}

#[derive(Debug, Clone)]
struct TermCandidate {
    term: String,
    score: f64,
    df: usize,
}

fn cluster_topics(
    files: &[&FileSnapshot],
    org: &EffectiveOrganization<'_>,
) -> HashMap<PathBuf, TopicAssignment> {
    let min_group = org.min_topic_group_size.max(2);
    if files.len() < min_group {
        return HashMap::new();
    }

    let stopwords: HashSet<&'static str> = STOPWORDS.iter().copied().collect();

    let mut raw_docs: Vec<HashMap<String, RawTermStats>> = Vec::with_capacity(files.len());
    let mut all_terms: HashSet<String> = HashSet::new();

    for file in files {
        let mut term_map: HashMap<String, RawTermStats> = HashMap::new();

        if let Some(stem) = file.path.file_stem() {
            let stem_str = stem.to_string_lossy();
            for surface in extract_surface_words(&stem_str) {
                let folded = fold_text(&surface);
                if is_eligible_topic_token(&folded, &stopwords) {
                    add_term_weight(&mut term_map, folded.clone(), &surface, 2.0);
                    all_terms.insert(folded);
                }
            }
        }

        if let Some(ref preview) = file.content_preview {
            for surface in extract_surface_words(preview) {
                let folded = fold_text(&surface);
                if is_eligible_topic_token(&folded, &stopwords) {
                    add_term_weight(&mut term_map, folded.clone(), &surface, 1.0);
                    all_terms.insert(folded);
                }
            }
        }

        raw_docs.push(term_map);
    }

    let mut canonical_docs: Vec<HashMap<String, f64>> = Vec::with_capacity(files.len());
    let mut surface_counts: HashMap<String, HashMap<String, usize>> = HashMap::new();

    for doc in raw_docs {
        let mut merged: HashMap<String, f64> = HashMap::new();
        for (term, stats) in doc {
            let canonical = canonicalize_plural(&term, &all_terms);
            *merged.entry(canonical.clone()).or_insert(0.0) += stats.weight;
            let entry = surface_counts.entry(canonical).or_default();
            for (surface, count) in stats.forms {
                *entry.entry(surface).or_insert(0) += count;
            }
        }
        canonical_docs.push(merged);
    }

    let non_empty_docs = canonical_docs.iter().filter(|d| !d.is_empty()).count();
    if non_empty_docs < min_group {
        return HashMap::new();
    }

    let mut df_map: HashMap<String, usize> = HashMap::new();
    for doc in &canonical_docs {
        for term in doc.keys() {
            *df_map.entry(term.clone()).or_insert(0) += 1;
        }
    }

    let mut doc_candidates: Vec<Vec<TermCandidate>> = Vec::with_capacity(files.len());
    let n_docs = non_empty_docs as f64;

    for doc in &canonical_docs {
        let mut candidates = Vec::new();
        for (term, &raw_weight) in doc {
            let df = df_map.get(term).copied().unwrap_or(0);
            if df < min_group {
                continue;
            }
            let tf_weight = 1.0 + raw_weight.max(1.0).ln();
            let idf = ((n_docs + 1.0) / (df as f64 + 0.5)).ln() + 1.0;
            candidates.push(TermCandidate {
                term: term.clone(),
                score: tf_weight * idf,
                df,
            });
        }
        candidates.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| b.df.cmp(&a.df))
                .then_with(|| a.term.cmp(&b.term))
        });
        doc_candidates.push(candidates);
    }

    let mut assigned: Vec<Option<String>> = doc_candidates
        .iter()
        .map(|list| list.first().map(|c| c.term.clone()))
        .collect();

    let mut term_counts: HashMap<String, usize> = HashMap::new();
    for term in assigned.iter().flatten() {
        *term_counts.entry(term.clone()).or_insert(0) += 1;
    }

    let accepted_terms: HashSet<String> = term_counts
        .iter()
        .filter(|&(_, &count)| count >= min_group)
        .map(|(t, _)| t.clone())
        .collect();

    for (idx, choice) in assigned.iter_mut().enumerate() {
        let currently_valid = choice.as_ref().is_some_and(|t| accepted_terms.contains(t));
        if !currently_valid {
            let fallback_accepted = doc_candidates[idx]
                .iter()
                .find(|c| accepted_terms.contains(&c.term))
                .map(|c| c.term.clone());
            if let Some(term) = fallback_accepted {
                *choice = Some(term);
            }
        }
    }

    let mut post_counts: HashMap<String, usize> = HashMap::new();
    for term in assigned.iter().flatten() {
        *post_counts.entry(term.clone()).or_insert(0) += 1;
    }

    for choice in &mut assigned {
        let valid = choice
            .as_ref()
            .is_some_and(|t| post_counts.get(t).copied().unwrap_or(0) >= min_group);
        if !valid {
            *choice = None;
        }
    }

    let any_valid = assigned.iter().any(|c| c.is_some());
    if !any_valid {
        let mut support_counts: HashMap<String, usize> = HashMap::new();
        for candidates in &doc_candidates {
            for c in candidates {
                *support_counts.entry(c.term.clone()).or_insert(0) += 1;
            }
        }
        let mut best_shared: Option<(String, usize, f64)> = None;
        for (idx, candidates) in doc_candidates.iter().enumerate() {
            for c in candidates {
                let support = support_counts.get(&c.term).copied().unwrap_or(0);
                if support < min_group {
                    continue;
                }
                let total_score: f64 = doc_candidates
                    .iter()
                    .filter_map(|list| list.iter().find(|cand| cand.term == c.term))
                    .map(|cand| cand.score)
                    .sum();
                let replace = match &best_shared {
                    None => true,
                    Some((best_t, best_sup, best_sc)) => {
                        (support, total_score as i64) > (*best_sup, *best_sc as i64)
                            || (support == *best_sup
                                && (total_score - best_sc).abs() < 1e-6
                                && c.term < *best_t)
                    }
                };
                if replace {
                    best_shared = Some((c.term.clone(), support, total_score));
                }
            }
            let _ = idx;
        }
        if let Some((shared_term, _, _)) = best_shared {
            for (idx, candidates) in doc_candidates.iter().enumerate() {
                if candidates.iter().any(|c| c.term == shared_term) {
                    assigned[idx] = Some(shared_term.clone());
                }
            }
        }
    }

    let mut result = HashMap::new();
    for (idx, opt_term) in assigned.into_iter().enumerate() {
        let Some(term) = opt_term else {
            continue;
        };
        let display_raw = pick_best_display_form(&term, &surface_counts);
        let title_cased = title_case_word(&display_raw);
        let folder_name = sanitize_folder_segment(&title_cased, "Tema");
        result.insert(
            files[idx].path.clone(),
            TopicAssignment {
                slug: term,
                folder_name,
            },
        );
    }

    result
}

#[derive(Default)]
struct RawTermStats {
    weight: f64,
    forms: HashMap<String, usize>,
}

fn add_term_weight(
    map: &mut HashMap<String, RawTermStats>,
    folded: String,
    surface: &str,
    weight: f64,
) {
    let entry = map.entry(folded).or_default();
    entry.weight += weight;
    *entry.forms.entry(surface.to_lowercase()).or_insert(0) += 1;
}

fn canonicalize_plural(term: &str, vocab: &HashSet<String>) -> String {
    if term.len() >= 6 && term.ends_with("es") {
        let root = &term[..term.len() - 2];
        if vocab.contains(root) {
            return root.to_owned();
        }
    }
    if term.len() >= 5 && term.ends_with('s') {
        let root = &term[..term.len() - 1];
        if vocab.contains(root) {
            return root.to_owned();
        }
    }
    term.to_owned()
}

fn pick_best_display_form(
    canonical: &str,
    surface_counts: &HashMap<String, HashMap<String, usize>>,
) -> String {
    let Some(forms) = surface_counts.get(canonical) else {
        return canonical.to_owned();
    };
    forms
        .iter()
        .max_by(|(word_a, count_a), (word_b, count_b)| {
            count_a
                .cmp(count_b)
                .then_with(|| word_a.len().cmp(&word_b.len()))
                .then_with(|| word_b.cmp(word_a))
        })
        .map(|(word, _)| word.clone())
        .unwrap_or_else(|| canonical.to_owned())
}

fn is_eligible_topic_token(folded: &str, stopwords: &HashSet<&'static str>) -> bool {
    if folded.len() < 3 || folded.len() > 120 {
        return false;
    }
    if !folded.chars().any(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    if folded.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    !stopwords.contains(folded)
}

fn keyword_token_matches(token: &str, folded_kw: &str) -> bool {
    if token == folded_kw {
        return true;
    }
    if folded_kw.len() >= 5 && token.starts_with(folded_kw) && token.len() <= folded_kw.len() + 3 {
        return true;
    }
    false
}

fn extract_tokens(input: &str) -> Vec<String> {
    extract_surface_words(input)
        .into_iter()
        .map(|w| fold_text(&w))
        .filter(|w| !w.is_empty())
        .collect()
}

fn count_folded_tokens(input: &str) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for word in extract_surface_words(input) {
        let folded = fold_text(&word);
        if !folded.is_empty() {
            *counts.entry(folded).or_insert(0) += 1;
        }
    }
    counts
}

fn extract_surface_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn fold_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars().flat_map(|c| c.to_lowercase()) {
        let mapped = match ch {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        };
        if mapped.is_alphanumeric() || mapped == ' ' {
            out.push(mapped);
        } else if mapped == '_' || mapped == '-' {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn title_case_word(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::new();
    for up in first.to_uppercase() {
        out.push(up);
    }
    for ch in chars {
        for low in ch.to_lowercase() {
            out.push(low);
        }
    }
    out
}

pub fn sanitize_folder_segment(raw: &str, prefix_if_reserved: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| {
            (c as u32) >= 32 && !['<', '>', ':', '"', '/', '\\', '|', '?', '*'].contains(&c)
        })
        .collect();
    let trimmed = cap_and_trim_segment(&cleaned);
    let candidate = if trimmed.is_empty() {
        cap_and_trim_segment(prefix_if_reserved)
    } else {
        trimmed
    };
    if candidate.is_empty() {
        return "Tema".to_owned();
    }
    if validate_windows_filename_str(&candidate).is_ok() {
        candidate
    } else {
        let prefixed = format!("{prefix_if_reserved} {candidate}");
        cap_and_trim_segment(&prefixed)
    }
}

fn cap_and_trim_segment(input: &str) -> String {
    let trimmed_start = input.trim_start();
    let truncated: String = trimmed_start.chars().take(48).collect();
    truncated.trim_end_matches(['.', ' ']).to_owned()
}
