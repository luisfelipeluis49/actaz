use app::services::draft_lint::{
    DraftLintConfig, MAX_LINT_BYTES, RULE_CHATBOT_RESIDUE, RULE_DECORATIVE_MARKDOWN, RULE_FILLER_DISCLAIMER,
    RULE_FORCED_TRIAD, RULE_REPEATED_REEXPLAINING, lint_pt_br,
};

#[test]
fn chatbot_residue_flags_openers_and_closers_and_allows_legal_prose() {
    let draft = concat!(
        "Claro! Aqui está o rascunho da contestação.\n",
        "Como assistente de IA, organizei os tópicos.\n",
        "Espero que isso ajude. Me avise se desejar novos ajustes."
    );
    let hints = lint_pt_br(draft, &DraftLintConfig::default());
    let matched: Vec<&str> = hints
        .iter()
        .filter(|h| h.rule_id == RULE_CHATBOT_RESIDUE)
        .map(|h| h.excerpt.as_str())
        .collect();
    assert!(matched.iter().any(|e| e.contains("Claro!")));
    assert!(matched.iter().any(|e| e.contains("Aqui está o rascunho")));
    assert!(matched.iter().any(|e| e.contains("Como assistente de IA")));
    assert!(matched.iter().any(|e| e.contains("Espero que isso ajude")));
    assert!(matched.iter().any(|e| e.contains("Me avise se desejar")));

    let legal = "Resta claro nos autos que o réu foi citado validamente.\nCom certeza jurídica, impõe-se a procedência do pedido.";
    let clean = lint_pt_br(legal, &DraftLintConfig::default());
    assert!(
        clean.iter().all(|h| h.rule_id != RULE_CHATBOT_RESIDUE),
        "unexpected chatbot hints: {clean:?}"
    );
}

#[test]
fn filler_disclaimer_flags_ai_transitions_and_allows_procedural_prose() {
    let draft = concat!(
        "Vale ressaltar que o contrato prevê multa moratória.\n",
        "É importante destacar que a notificação foi recebida.\n",
        "Em última análise, o pedido merece acolhimento.\n",
        "Este texto tem caráter meramente informativo e não substitui a consulta a um advogado."
    );
    let hints = lint_pt_br(draft, &DraftLintConfig::default());
    let matched: Vec<&str> = hints
        .iter()
        .filter(|h| h.rule_id == RULE_FILLER_DISCLAIMER)
        .map(|h| h.excerpt.as_str())
        .collect();
    assert_eq!(matched.len(), 4, "expected 4 filler/disclaimer hints: {matched:?}");

    let legal = concat!(
        "Cumpre ao autor comprovar o fato constitutivo de seu direito (art. 373, I, CPC).\n",
        "Cabe agravo de instrumento contra a decisão interlocutória.\n",
        "Ressalta-se o art. 219 do CPC quanto à contagem em dias úteis."
    );
    let clean = lint_pt_br(legal, &DraftLintConfig::default());
    assert!(
        clean.iter().all(|h| h.rule_id != RULE_FILLER_DISCLAIMER),
        "unexpected filler hints: {clean:?}"
    );
}

#[test]
fn decorative_markdown_flags_excess_bold_headings_and_emojis() {
    let draft = concat!(
        "### Fatos\n### Direito\n#### Pedidos\n",
        "- ✅ **Análise:** contrato válido.\n",
        "- 📌 **Conclusão:** dívida exigível.\n",
        "- ⚖️ **Risco:** baixo.\n",
        "- **Próximos passos:** protocolar inicial."
    );
    let hints = lint_pt_br(draft, &DraftLintConfig::default());
    let decorative: Vec<&str> = hints
        .iter()
        .filter(|h| h.rule_id == RULE_DECORATIVE_MARKDOWN)
        .map(|h| h.excerpt.as_str())
        .collect();
    assert!(decorative.iter().any(|e| e.starts_with("### Fatos")));
    assert!(decorative.contains(&"**Análise:**"));
    assert!(decorative.iter().any(|e| e.contains('✅')));
    assert!(decorative.iter().any(|e| e.contains('⚖')));
    assert_eq!(decorative.len(), 10, "3 headings + 4 bold + 3 emojis: {decorative:?}");

    let clean_petition = concat!(
        "I - DOS FATOS\n",
        "1. Do Direito\n",
        "O **art. 927 do Código Civil** impõe o dever de reparar, conforme **Súmula 37 do STJ**."
    );
    let clean = lint_pt_br(clean_petition, &DraftLintConfig::default());
    assert!(
        clean.iter().all(|h| h.rule_id != RULE_DECORATIVE_MARKDOWN),
        "unexpected markdown hints: {clean:?}"
    );
}

#[test]
fn forced_triad_flags_ai_rhetoric_and_allows_legal_enumerations() {
    let draft = concat!(
        "A medida é não apenas célere, mas também transparente para as partes.\n",
        "Buscamos um parecer claro, objetivo e eficiente sobre o contrato."
    );
    let hints = lint_pt_br(draft, &DraftLintConfig::default());
    let triads: Vec<&str> = hints
        .iter()
        .filter(|h| h.rule_id == RULE_FORCED_TRIAD)
        .map(|h| h.excerpt.as_str())
        .collect();
    assert_eq!(triads.len(), 2, "expected 2 forced_triad hints: {triads:?}");

    let legal = concat!(
        "Requer a condenação ao pagamento de juros, correção monetária e honorários advocatícios.\n",
        "Intimem-se autor, réu e litisconsorte nos termos dos arts. 186, 187 e 927 do Código Civil."
    );
    let clean = lint_pt_br(legal, &DraftLintConfig::default());
    assert!(
        clean.iter().all(|h| h.rule_id != RULE_FORCED_TRIAD),
        "unexpected forced_triad hints: {clean:?}"
    );
}

#[test]
fn repeated_reexplaining_flags_second_onward_and_allows_single_marker() {
    let draft = concat!(
        "O prazo expirou em 10/03/2026, ou seja, houve preclusão temporal.\n",
        "Em outras palavras, não cabe mais impugnação.\n",
        "Em síntese, o recurso é intempestivo."
    );
    let hints = lint_pt_br(draft, &DraftLintConfig::default());
    let repeated: Vec<&str> = hints
        .iter()
        .filter(|h| h.rule_id == RULE_REPEATED_REEXPLAINING)
        .map(|h| h.excerpt.as_str())
        .collect();
    assert_eq!(repeated, vec!["Em outras palavras,", "Em síntese,"]);

    let single = "O prazo é contado em dias úteis, ou seja, excluem-se sábados, domingos e feriados.";
    let clean = lint_pt_br(single, &DraftLintConfig::default());
    assert!(
        clean.iter().all(|h| h.rule_id != RULE_REPEATED_REEXPLAINING),
        "single marker must not trigger: {clean:?}"
    );
}

#[test]
fn config_toggles_and_max_hints_cap_output() {
    let draft = concat!(
        "Claro! Vale ressaltar que o texto é claro, objetivo e transparente.\n",
        "Ou seja, há risco. Em síntese, revise. ✅ 📌"
    );
    let disabled = DraftLintConfig::with_disabled_rules(&[RULE_CHATBOT_RESIDUE, RULE_FORCED_TRIAD]);
    let hints = lint_pt_br(draft, &disabled);
    assert!(hints.iter().all(|h| h.rule_id != RULE_CHATBOT_RESIDUE));
    assert!(hints.iter().all(|h| h.rule_id != RULE_FORCED_TRIAD));
    assert!(hints.iter().any(|h| h.rule_id == RULE_FILLER_DISCLAIMER));

    let capped = DraftLintConfig {
        max_hints: 2,
        ..DraftLintConfig::default()
    };
    let capped_hints = lint_pt_br(draft, &capped);
    assert_eq!(capped_hints.len(), 2);
    assert!(capped_hints[0].start <= capped_hints[1].start);
}

#[test]
fn multibyte_ptbr_char_offsets_and_line_numbers_are_exact() {
    let draft = "Art. 1º, § 2º — Ação de cobrança.\nNa petição, vale ressaltar que há mora.";
    let hints = lint_pt_br(draft, &DraftLintConfig::default());
    assert_eq!(hints.len(), 1);

    let hint = &hints[0];
    assert_eq!(hint.rule_id, RULE_FILLER_DISCLAIMER);
    assert_eq!(hint.line, 2);
    assert_eq!(hint.excerpt, "vale ressaltar que");

    let sliced: String = draft.chars().skip(hint.start).take(hint.end - hint.start).collect();
    assert_eq!(sliced, "vale ressaltar que");
}

#[test]
fn decorative_markdown_ignores_non_listed_symbols_with_variation_selector() {
    let draft = "©\u{fe0f} 2026 — Marca ®\u{fe0f} e ™\u{fe0f} (ℹ️ nota)";
    let hints = lint_pt_br(draft, &DraftLintConfig::default());
    assert!(
        hints.iter().all(|h| h.rule_id != RULE_DECORATIVE_MARKDOWN),
        "variation selector must not trigger decorative_markdown: {hints:?}"
    );
}

#[test]
fn forced_triad_does_not_clip_currency_or_legal_abbreviations() {
    let legal = concat!(
        "Requer não apenas a rescisão, mas também o pagamento de R$ 1.000,00 nos termos do art. 5º.\n",
        "Pleiteia não apenas a revisão, mas também o disposto no art. único."
    );
    let hints = lint_pt_br(legal, &DraftLintConfig::default());
    assert!(
        hints.iter().all(|h| h.rule_id != RULE_FORCED_TRIAD),
        "legal currency/abbreviation clause must not trigger forced_triad: {hints:?}"
    );

    let ai = "Mais do que uma formalidade, trata-se de garantia essencial.";
    let ai_hints = lint_pt_br(ai, &DraftLintConfig::default());
    assert!(ai_hints.iter().any(|h| h.rule_id == RULE_FORCED_TRIAD));
}

#[test]
fn additional_chatbot_and_reexplain_phrases_are_detected() {
    let draft = concat!(
        "Aqui está uma minuta inicial.\n",
        "Como modelo de linguagem, revise os fatos.\n",
        "Ou seja, há mora. Em suma, cabe cobrança."
    );
    let hints = lint_pt_br(draft, &DraftLintConfig::default());
    let excerpts: Vec<&str> = hints.iter().map(|h| h.excerpt.as_str()).collect();
    assert!(excerpts.contains(&"Aqui está uma minuta"));
    assert!(excerpts.contains(&"Como modelo de linguagem"));
    assert!(excerpts.contains(&"Em suma,"));
}

#[test]
fn large_draft_over_byte_cap_is_bounded_and_utf8_safe() {
    let unit = "Ação **destaque** jurídica com acentuação.\n";
    let repetitions = (MAX_LINT_BYTES / unit.len()) + 600;
    let huge = unit.repeat(repetitions);
    assert!(huge.len() > 120_000);

    let config = DraftLintConfig::default();
    let hints = lint_pt_br(&huge, &config);
    assert_eq!(hints.len(), config.max_hints);
    assert!(hints.windows(2).all(|w| w[0].start <= w[1].start));

    let mut boundary_draft = "a".repeat(MAX_LINT_BYTES - 1);
    boundary_draft.push('ç');
    boundary_draft.push_str(" **negrito** ");
    let boundary_hints = lint_pt_br(&boundary_draft, &config);
    assert!(boundary_hints.len() <= config.max_hints);
}
