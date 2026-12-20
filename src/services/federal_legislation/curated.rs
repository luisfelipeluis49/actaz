//! Curated offline federal legislation fixture set (#216, ADR 0081).
//!
//! Used by offline tests and local seeding with zero network calls.

use laravel::time::Timestamp;

use super::{ArticleAlinea, ArticleImportRecord, ArticleInciso, ArticleParagraph, NormImportRecord};

fn fixture_timestamp() -> Timestamp {
    "2026-12-20T12:00:00Z".parse().expect("valid fixture timestamp")
}

/// Returns curated official Brazilian federal norms covering CPC/2015, LGPD, EOAB, and CC/2002.
pub fn curated_federal_norms() -> Vec<NormImportRecord> {
    vec![cpc_2015(), lgpd_2018(), eoab_1994(), codigo_civil_2002()]
}

fn cpc_2015() -> NormImportRecord {
    let ts = fixture_timestamp();
    let url = "https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm";
    NormImportRecord {
        urn: "urn:lex:br:federal:lei:2015-03-16;13105".to_string(),
        norm_type: "lei_ordinaria".to_string(),
        code: "CPC/2015".to_string(),
        number: "13.105".to_string(),
        year: 2015,
        title: "Código de Processo Civil".to_string(),
        ementa: "Institui o Código de Processo Civil.".to_string(),
        source_url: url.to_string(),
        content_sha256: None,
        validity_status: "vigente".to_string(),
        validity_checked_at: Some(ts),
        fetched_at: ts,
        articles: vec![cpc_art_189(url, ts), cpc_art_219(url, ts)],
    }
}

fn cpc_art_189(url: &str, ts: Timestamp) -> ArticleImportRecord {
    let caput = "Os atos processuais são públicos, todavia tramitam em segredo de justiça os processos:";
    let incisos = vec![
        inciso("I", "em que o exija o interesse público ou social;"),
        inciso(
            "II",
            "que versem sobre casamento, separação de corpos, divórcio, separação, união estável, filiação, alimentos e guarda de crianças e adolescentes;",
        ),
        inciso(
            "III",
            "em que constem dados protegidos pelo direito constitucional à intimidade;",
        ),
        inciso(
            "IV",
            "que versem sobre arbitragem, inclusive sobre cumprimento de carta arbitral, desde que a confidencialidade estipulada na arbitragem seja comprovada perante o juízo.",
        ),
    ];
    let paragraphs = vec![paragraph(
        "1",
        "O direito de consultar os autos de processo que tramite em segredo de justiça e de pedir certidões de seus atos é restrito às partes e aos seus procuradores.",
    )];
    let full_text = format!(
        "Art. 189. {caput}\nI - {}\nII - {}\nIII - {}\nIV - {}\n§ 1º {}",
        incisos[0].text, incisos[1].text, incisos[2].text, incisos[3].text, paragraphs[0].text
    );
    ArticleImportRecord {
        article_key: "189".to_string(),
        article_label: "Art. 189".to_string(),
        caput: caput.to_string(),
        paragraphs,
        incisos,
        full_text,
        revoked: false,
        revoked_by: None,
        redacao_dada_por: None,
        source_url: format!("{url}#art189"),
        content_sha256: None,
        fetched_at: ts,
    }
}

fn cpc_art_219(url: &str, ts: Timestamp) -> ArticleImportRecord {
    let caput =
        "Na contagem de prazo em dias, estabelecido por lei ou pelo juiz, computar-se-ão somente os dias úteis.";
    let paragraphs = vec![paragraph(
        "unico",
        "O disposto neste artigo aplica-se somente aos prazos processuais.",
    )];
    let full_text = format!("Art. 219. {caput}\nParágrafo único. {}", paragraphs[0].text);
    ArticleImportRecord {
        article_key: "219".to_string(),
        article_label: "Art. 219".to_string(),
        caput: caput.to_string(),
        paragraphs,
        incisos: Vec::new(),
        full_text,
        revoked: false,
        revoked_by: None,
        redacao_dada_por: None,
        source_url: format!("{url}#art219"),
        content_sha256: None,
        fetched_at: ts,
    }
}

fn lgpd_2018() -> NormImportRecord {
    let ts = fixture_timestamp();
    let url = "https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709.htm";
    NormImportRecord {
        urn: "urn:lex:br:federal:lei:2018-08-14;13709".to_string(),
        norm_type: "lei_ordinaria".to_string(),
        code: "LGPD".to_string(),
        number: "13.709".to_string(),
        year: 2018,
        title: "Lei Geral de Proteção de Dados Pessoais".to_string(),
        ementa: "Lei Geral de Proteção de Dados Pessoais (LGPD).".to_string(),
        source_url: url.to_string(),
        content_sha256: None,
        validity_status: "vigente".to_string(),
        validity_checked_at: Some(ts),
        fetched_at: ts,
        articles: vec![lgpd_art_12(url, ts), lgpd_art_18(url, ts), lgpd_art_33(url, ts)],
    }
}

fn lgpd_art_12(url: &str, ts: Timestamp) -> ArticleImportRecord {
    let caput = "Os dados anonimizados não serão considerados dados pessoais para os fins desta Lei, salvo quando o processo de anonimização ao qual foram submetidos for revertido, utilizando exclusivamente meios próprios, ou quando, com esforços razoáveis, puder ser revertido.";
    let paragraphs = vec![paragraph(
        "1",
        "A determinação do que seja razoável deve levar em consideração fatores objetivos, tais como custo e tempo necessários para reverter o processo de anonimização, de acordo com as tecnologias disponíveis, e a utilização exclusiva de meios próprios.",
    )];
    let full_text = format!("Art. 12. {caput}\n§ 1º {}", paragraphs[0].text);
    ArticleImportRecord {
        article_key: "12".to_string(),
        article_label: "Art. 12".to_string(),
        caput: caput.to_string(),
        paragraphs,
        incisos: Vec::new(),
        full_text,
        revoked: false,
        revoked_by: None,
        redacao_dada_por: None,
        source_url: format!("{url}#art12"),
        content_sha256: None,
        fetched_at: ts,
    }
}

fn lgpd_art_18(url: &str, ts: Timestamp) -> ArticleImportRecord {
    let caput = "O titular dos dados pessoais tem direito a obter do controlador, em relação aos dados do titular por ele tratados, a qualquer momento e mediante requisição:";
    let incisos = vec![
        inciso("I", "confirmação da existência de tratamento;"),
        inciso("II", "acesso aos dados;"),
        inciso("III", "correção de dados incompletos, inexatos ou desatualizados;"),
        inciso(
            "IV",
            "anonimização, bloqueio ou eliminação de dados desnecessários, excessivos ou tratados em desconformidade com o disposto nesta Lei;",
        ),
    ];
    let paragraphs = vec![paragraph(
        "1",
        "O titular dos dados pessoais tem o direito de peticionar em relação aos seus dados contra o controlador perante a autoridade nacional.",
    )];
    let full_text = format!(
        "Art. 18. {caput}\nI - {}\nII - {}\nIII - {}\nIV - {}\n§ 1º {}",
        incisos[0].text, incisos[1].text, incisos[2].text, incisos[3].text, paragraphs[0].text
    );
    ArticleImportRecord {
        article_key: "18".to_string(),
        article_label: "Art. 18".to_string(),
        caput: caput.to_string(),
        paragraphs,
        incisos,
        full_text,
        revoked: false,
        revoked_by: None,
        redacao_dada_por: None,
        source_url: format!("{url}#art18"),
        content_sha256: None,
        fetched_at: ts,
    }
}

fn lgpd_art_33(url: &str, ts: Timestamp) -> ArticleImportRecord {
    let caput = "A transferência internacional de dados pessoais somente é permitida nos seguintes casos:";
    let inciso_ii = ArticleInciso {
        number: "II".to_string(),
        text: "quando o controlador oferecer e comprovar garantias de cumprimento dos princípios, dos direitos do titular e do regime de proteção de dados previstos nesta Lei, na forma de:".to_string(),
        redacao_dada_por: None,
        revoked: false,
        revoked_by: None,
        alineas: vec![
            alinea("a", "cláusulas contratuais específicas para determinada transferência;"),
            alinea("b", "cláusulas-padrão contratuais;"),
        ],
    };
    let incisos = vec![
        inciso(
            "I",
            "para países ou organismos internacionais que proporcionem grau de proteção de dados pessoais adequado ao previsto nesta Lei;",
        ),
        inciso_ii,
    ];
    let full_text = format!(
        "Art. 33. {caput}\nI - {}\nII - {}\na) {}\nb) {}",
        incisos[0].text, incisos[1].text, incisos[1].alineas[0].text, incisos[1].alineas[1].text
    );
    ArticleImportRecord {
        article_key: "33".to_string(),
        article_label: "Art. 33".to_string(),
        caput: caput.to_string(),
        paragraphs: Vec::new(),
        incisos,
        full_text,
        revoked: false,
        revoked_by: None,
        redacao_dada_por: None,
        source_url: format!("{url}#art33"),
        content_sha256: None,
        fetched_at: ts,
    }
}

fn eoab_1994() -> NormImportRecord {
    let ts = fixture_timestamp();
    let url = "https://www.planalto.gov.br/ccivil_03/leis/l8906.htm";
    NormImportRecord {
        urn: "urn:lex:br:federal:lei:1994-07-04;8906".to_string(),
        norm_type: "lei_ordinaria".to_string(),
        code: "EOAB".to_string(),
        number: "8.906".to_string(),
        year: 1994,
        title: "Estatuto da Advocacia e a Ordem dos Advogados do Brasil".to_string(),
        ementa: "Dispõe sobre o Estatuto da Advocacia e a Ordem dos Advogados do Brasil (OAB).".to_string(),
        source_url: url.to_string(),
        content_sha256: None,
        validity_status: "vigente".to_string(),
        validity_checked_at: Some(ts),
        fetched_at: ts,
        articles: vec![eoab_art_22(url, ts)],
    }
}

fn eoab_art_22(url: &str, ts: Timestamp) -> ArticleImportRecord {
    let caput = "A prestação de serviço profissional assegura aos inscritos na OAB o direito aos honorários convencionados, aos fixados por arbitramento judicial e aos de sucumbência.";
    let paragraphs = vec![ArticleParagraph {
        number: "2".to_string(),
        text: "Na falta de estipulação ou de acordo, os honorários são fixados por arbitramento judicial, em remuneração compatível com o trabalho e o valor econômico da questão, observado o disposto na tabela organizada pelo Conselho Seccional da OAB.".to_string(),
        redacao_dada_por: Some("Lei nº 14.365/2022".to_string()),
        revoked: false,
        revoked_by: None,
        incisos: Vec::new(),
    }];
    let full_text = format!("Art. 22. {caput}\n§ 2º {}", paragraphs[0].text);
    ArticleImportRecord {
        article_key: "22".to_string(),
        article_label: "Art. 22".to_string(),
        caput: caput.to_string(),
        paragraphs,
        incisos: Vec::new(),
        full_text,
        revoked: false,
        revoked_by: None,
        redacao_dada_por: Some("Lei nº 14.365/2022".to_string()),
        source_url: format!("{url}#art22"),
        content_sha256: None,
        fetched_at: ts,
    }
}

fn codigo_civil_2002() -> NormImportRecord {
    let ts = fixture_timestamp();
    let url = "https://www.planalto.gov.br/ccivil_03/leis/2002/l10406compilada.htm";
    NormImportRecord {
        urn: "urn:lex:br:federal:lei:2002-01-10;10406".to_string(),
        norm_type: "lei_ordinaria".to_string(),
        code: "CC/2002".to_string(),
        number: "10.406".to_string(),
        year: 2002,
        title: "Código Civil".to_string(),
        ementa: "Institui o Código Civil.".to_string(),
        source_url: url.to_string(),
        content_sha256: None,
        validity_status: "parcialmente_revogada".to_string(),
        validity_checked_at: Some(ts),
        fetched_at: ts,
        articles: vec![cc_art_1179(url, ts), cc_art_1195(url, ts)],
    }
}

fn cc_art_1179(url: &str, ts: Timestamp) -> ArticleImportRecord {
    let caput = "O empresário e a sociedade empresária são obrigados a seguir um sistema de contabilidade, mecanizado ou não, com base na escrituração uniforme de seus livros, em correspondência com a documentação respectiva, e a levantar anualmente o balanço patrimonial e o de resultado econômico.";
    ArticleImportRecord {
        article_key: "1179".to_string(),
        article_label: "Art. 1.179".to_string(),
        caput: caput.to_string(),
        paragraphs: vec![paragraph(
            "2",
            "É dispensado das exigências deste artigo o pequeno empresário a que se refere o art. 970.",
        )],
        incisos: Vec::new(),
        full_text: format!("Art. 1.179. {caput}"),
        revoked: false,
        revoked_by: None,
        redacao_dada_por: None,
        source_url: format!("{url}#art1179"),
        content_sha256: None,
        fetched_at: ts,
    }
}

fn cc_art_1195(url: &str, ts: Timestamp) -> ArticleImportRecord {
    let caput = "Dispositivo revogado de referência histórica para validação de aviso de revogação.";
    ArticleImportRecord {
        article_key: "1195".to_string(),
        article_label: "Art. 1.195".to_string(),
        caput: caput.to_string(),
        paragraphs: Vec::new(),
        incisos: Vec::new(),
        full_text: format!("Art. 1.195. {caput}"),
        revoked: true,
        revoked_by: Some("Lei nº 14.195/2021".to_string()),
        redacao_dada_por: None,
        source_url: format!("{url}#art1195"),
        content_sha256: None,
        fetched_at: ts,
    }
}

fn inciso(number: &str, text: &str) -> ArticleInciso {
    ArticleInciso {
        number: number.to_string(),
        text: text.to_string(),
        redacao_dada_por: None,
        revoked: false,
        revoked_by: None,
        alineas: Vec::new(),
    }
}

fn paragraph(number: &str, text: &str) -> ArticleParagraph {
    ArticleParagraph {
        number: number.to_string(),
        text: text.to_string(),
        redacao_dada_por: None,
        revoked: false,
        revoked_by: None,
        incisos: Vec::new(),
    }
}

fn alinea(letter: &str, text: &str) -> ArticleAlinea {
    ArticleAlinea {
        letter: letter.to_string(),
        text: text.to_string(),
        redacao_dada_por: None,
        revoked: false,
        revoked_by: None,
    }
}
