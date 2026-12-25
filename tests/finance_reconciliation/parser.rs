use app::services::bank_reconciliation as reconciliation;

#[test]
fn parser_accepts_both_ofx_dialects_and_pt_br_csv() {
    let sgml = reconciliation::parse_statement(include_bytes!("../fixtures/ofx/statement-1x.ofx")).unwrap();
    assert_eq!(sgml.file_kind, "ofx_sgml");
    assert_eq!(sgml.lines.len(), 2);
    assert_eq!(sgml.lines[0].amount_cents, 123_456);
    assert_eq!(sgml.lines[1].amount_cents, -2_590);
    assert_eq!(sgml.closing_balance_cents, Some(120_866));

    let xml = reconciliation::parse_statement(include_bytes!("../fixtures/ofx/statement-2x.ofx")).unwrap();
    assert_eq!(xml.file_kind, "ofx_xml");
    assert_eq!(xml.lines[0].amount_cents, -9_901);
    assert_eq!(xml.closing_balance_cents, Some(50_099));

    let csv = reconciliation::parse_statement(include_bytes!("../fixtures/ofx/statement.csv")).unwrap();
    assert_eq!(csv.file_kind, "csv");
    assert_eq!(csv.lines.len(), 3);
    assert_eq!(csv.lines[0].amount_cents, 123_456);
    assert_eq!(csv.lines[1].amount_cents, -2_590);
    assert_ne!(csv.lines[1].bank_txn_id, csv.lines[2].bank_txn_id);
    assert_eq!(csv.closing_balance_cents, None);
}

#[test]
fn parser_rejects_size_line_and_format_violations() {
    assert!(reconciliation::parse_statement(&vec![b'x'; reconciliation::MAX_FILE_BYTES + 1]).is_err());
    let mut too_many = String::from("data;descricao;valor\n");
    for day in 0..=reconciliation::MAX_STATEMENT_LINES {
        too_many.push_str(&format!("01/04/2027;Transação {day};1,00\n"));
    }
    assert!(reconciliation::parse_statement(too_many.as_bytes()).is_err());
    assert!(reconciliation::parse_statement(b"data;descricao;valor\n31/02/2027;Falha;1,00").is_err());
    assert!(reconciliation::parse_statement(b"data;descricao;valor\n01/04/2027;Zero;0,00").is_err());
    assert!(reconciliation::parse_statement(b"data;descricao;valor\n01/04/2027;Valor;1.23").is_err());
    assert!(
        reconciliation::parse_statement(b"<?xml version='1.0'?><OFX><STMTTRN><TRNAMT>5.00</TRNAMT></STMTTRN></OFX>")
            .is_err()
    );
}

fn malformed_statements(source: &str) -> [String; 11] {
    [
        source.replace("<DTPOSTED>20270403120000[-3:BRT]", "<DTPOSTED>20270403junk"),
        source.replace("</OFX>", ""),
        source.replace("</BANKTRANLIST>", ""),
        source.replace("<OFX>", "<OFX><STMTRS>"),
        source.replace("<TRNAMT>1234.56", "<TRNAMT>92233720368547758.08"),
        source.replace("<TRNAMT>1234.56", "<TRNAMT>1.234,56"),
        source.replace("<DTPOSTED>20270403120000[-3:BRT]", "<DTPOSTED>20270403120000[-3:]"),
        source
            .replace("<TRNAMT>1234.56", "<TRNAMT>+1234,56")
            .replace("<MEMO>Contrato de demonstracao", "<MEMO>A &amp; B &#x26; C"),
        source.replace("<OFX>", "<OFX><CURDEF>USD"),
        std::str::from_utf8(include_bytes!("../fixtures/ofx/statement-2x.ofx"))
            .unwrap()
            .replace("</STMTRS>", ""),
        source
            .replace("<BANKTRANLIST>", "<IGNORED>")
            .replace("</BANKTRANLIST>", "</IGNORED>"),
    ]
}

#[test]
fn parser_enforces_ofx_structure_and_strict_dates_and_decodes_entities() {
    let source = std::str::from_utf8(include_bytes!("../fixtures/ofx/statement-1x.ofx")).unwrap();
    let malformed = malformed_statements(source);
    for invalid in malformed.iter().take(7) {
        assert!(
            reconciliation::parse_statement(invalid.as_bytes()).is_err(),
            "accepted: {invalid}"
        );
    }
    assert!(reconciliation::parse_statement(malformed[8].as_bytes()).is_err());
    assert!(reconciliation::parse_statement(malformed[9].as_bytes()).is_err());
    assert!(reconciliation::parse_statement(malformed[10].as_bytes()).is_err());
    let xml_without_close = std::str::from_utf8(include_bytes!("../fixtures/ofx/statement-2x.ofx"))
        .unwrap()
        .replace("</OFX>", "");
    assert!(reconciliation::parse_statement(xml_without_close.as_bytes()).is_err());
    let valid = source.replace("<TRNAMT>1234.56", "<TRNAMT>+1234,56").replace(
        "<MEMO>Contrato de demonstracao",
        "<MEMO>A &amp; B &#x26; C &lt;D&gt; &quot;E&quot; &apos;F&apos;",
    );
    let parsed = reconciliation::parse_statement(valid.as_bytes()).unwrap();
    assert_eq!(parsed.lines[0].amount_cents, 123_456);
    assert_eq!(parsed.lines[0].memo, "A & B & C <D> \"E\" 'F'");
}

#[test]
fn parser_hashes_full_normalized_csv_description_and_accepts_exact_limits() {
    let prefix = "data;descricao;valor\n01/04/2027;";
    let suffix = ";1,00";
    let length = reconciliation::MAX_FILE_BYTES - prefix.len() - suffix.len();
    let exact = format!("{prefix}{}{suffix}", "x".repeat(length));
    assert_eq!(exact.len(), reconciliation::MAX_FILE_BYTES);
    assert!(reconciliation::parse_statement(exact.as_bytes()).is_ok());
    assert!(reconciliation::parse_statement(format!("{exact}x").as_bytes()).is_err());

    let mut rows = String::from("data;descricao;valor\n");
    for n in 0..reconciliation::MAX_STATEMENT_LINES {
        rows.push_str(&format!("01/04/2027;Linha {n};1,00\n"));
    }
    assert_eq!(
        reconciliation::parse_statement(rows.as_bytes()).unwrap().lines.len(),
        5_000
    );
    rows.push_str("01/04/2027;Linha extra;1,00\n");
    assert!(reconciliation::parse_statement(rows.as_bytes()).is_err());

    let long_a = format!("{}A", "x".repeat(255));
    let long_b = format!("{}B", "x".repeat(255));
    let csv = format!("data;descricao;valor\n01/04/2027;{long_a};1,00\n01/04/2027;{long_b};1,00");
    let parsed = reconciliation::parse_statement(csv.as_bytes()).unwrap();
    assert_ne!(parsed.lines[0].bank_txn_id, parsed.lines[1].bank_txn_id);
    assert_eq!(parsed.lines[0].memo.len(), 255);
}

#[test]
fn sgml_declared_windows_1252_is_decoded() {
    let mut bytes = include_bytes!("../fixtures/ofx/statement-1x.ofx").to_vec();
    let start = bytes
        .windows(b"demonstracao".len())
        .position(|window| window == b"demonstracao")
        .unwrap();
    let end = start + b"demonstracao".len();
    bytes.splice(
        start..end,
        [b'd', b'e', b'm', b'o', b'n', b's', b't', b'r', b'a', 0xe7, 0xe3, b'o'],
    );
    let parsed = reconciliation::parse_statement(&bytes).unwrap();
    assert!(parsed.lines[0].memo.contains("demonstração"));
}

fn refusal(file: &[u8]) -> String {
    match reconciliation::parse_statement(file) {
        Err(reconciliation::StatementError::Csv(faults)) => faults.message(),
        other => panic!("expected a CSV refusal, got {other:?}"),
    }
}

#[test]
fn a_refused_csv_says_which_lines_and_why_without_their_content() {
    let message = refusal(
        "data;descricao;valor\n31/02/2027;Segredo A;1,00\n01/04/2027;Segredo B;1.23\n01/04/2027;Segredo C;0,00\n\n01/04/2027;Segredo D"
            .as_bytes(),
    );
    assert_eq!(
        message,
        "Nada foi importado: 5 linhas com problema.\n\
         Linha 2: data inválida; use dd/mm/aaaa.\n\
         Linha 3: valor inválido; use reais com vírgula, como -1.234,56.\n\
         Linha 4: o valor é zero.\n\
         Linha 5: linha em branco.\n\
         Linha 6: há 2 colunas, e são 3 (data;descricao;valor), separadas por ponto e vírgula."
    );
}

#[test]
fn only_the_first_ten_faults_are_listed_and_all_are_counted() {
    let file = format!("\n\ndata;descricao;valor\n{}", "x;y;z\n".repeat(12));
    let message = refusal(file.as_bytes());
    assert!(message.starts_with("Nada foi importado: 12 linhas com problema. As 10 primeiras:\nLinha 4:"));
    assert_eq!(message.lines().count(), 11);
    assert!(message.ends_with("Linha 13: data inválida; use dd/mm/aaaa."));
}

#[test]
fn a_fault_of_the_whole_file_names_its_line() {
    let separator = refusal(b"data,descricao,valor\n01/04/2027,A,1");
    assert!(separator.contains("Linha 1: as colunas devem ser separadas por ponto e vírgula"));
    let missing = refusal(b"data;historico\n01/04/2027;A");
    assert!(
        missing.contains("faltam colunas no cabeçalho (descricao, valor)"),
        "{missing}"
    );
    let latin1 = refusal(b"data;descricao;valor\n01/04/2027;Transfer\xeancia;1,00");
    assert!(latin1.contains("Linha 2: o arquivo não está em UTF-8"), "{latin1}");
    assert!(refusal(b"").contains("o arquivo está vazio"));
    assert!(refusal(b"data;descricao;valor\n").contains("só há o cabeçalho"));
    assert!(refusal(b"data;descricao;valor\n01/04/2027;\"A;1,00").contains("Linha 2: aspas"));
}

#[test]
fn a_lone_ampersand_in_a_description_is_kept() {
    let file = b"data;descricao;valor\n01/04/2027;Silva & Filhos;1,00";
    let parsed = reconciliation::parse_statement(file).expect("accepted");
    assert_eq!(parsed.lines[0].memo, "Silva & Filhos");
}
