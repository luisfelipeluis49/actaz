use super::*;

fn parts(text: &str) -> Vec<String> {
    party_names(text, None).into_iter().skip(1).collect()
}

/// João Lima and Ana Reis, in the ways that lawyers write two people.
const LISTS: &[&str] = &[
    "João Lima; Ana Reis",
    "João Lima;Ana Reis",
    "João Lima\nAna Reis",
    "João Lima\r\nAna Reis",
    "João Lima, Ana Reis",
    "João Lima,Ana Reis",
    "João Lima (Ana Reis)",
    "João Lima | Ana Reis",
    "João Lima / Ana Reis",
    "João Lima/Ana Reis",
    "João Lima/ Ana Reis",
    "João Lima /Ana Reis",
    "João Lima & Ana Reis",
    "João Lima e Ana Reis",
    "JOÃO LIMA E ANA REIS",
    "João Lima ou Ana Reis",
    "João Lima e/ou Ana Reis",
    "João Lima E/OU Ana Reis",
    "João Lima x Ana Reis",
    "João Lima X Ana Reis",
    "João Lima vs Ana Reis",
    "João Lima vs. Ana Reis",
    "João Lima versus Ana Reis",
    "João Lima c/ Ana Reis",
    "João Lima C/Ana Reis",
    "João Lima s/m Ana Reis",
    "1) João Lima 2) Ana Reis",
    "1)João Lima 2)Ana Reis",
    "(1) João Lima (2) Ana Reis",
    "a) João Lima b) Ana Reis",
    "I) João Lima II) Ana Reis",
    "1. João Lima 2. Ana Reis",
    "1.João Lima 2.Ana Reis",
    "1 - João Lima 2 - Ana Reis",
    "- João Lima\n- Ana Reis",
    "• João Lima • Ana Reis",
    "João Lima - Ana Reis",
    "João Lima- Ana Reis",
    "João Lima – Ana Reis",
    "João Lima—Ana Reis",
    "João Lima + Ana Reis",
    "João Lima+Ana Reis",
    "João Lima representado por Ana Reis",
    "João Lima, representado(a) por Ana Reis",
    "João Lima, neste ato representado por seu sócio administrador Ana Reis",
    "João Lima rep. por Ana Reis",
    "João Lima, assistido por sua mãe Ana Reis",
    "João Lima na pessoa de Ana Reis",
    "João Lima e sua esposa Ana Reis",
    "João Lima e esposa Ana Reis",
    "JOÃO LIMA E SUA ESPOSA, ANA REIS",
    "Réu: João Lima; Ré: Ana Reis",
    "1º réu: João Lima, 2ª ré: Ana Reis",
    "João Lima e Ana Reis e outros (3)",
    "Espólio de João Lima, inventariante Ana Reis",
    "Sr. João Lima e Sra. Ana Reis",
    "João Lima CPF 123.456.789-00; Ana Reis",
    "João Lima CPF nº 123.456.789-00 e Ana Reis",
    "João Lima CPF: 123.456.789-00, Ana Reis CPF: 987.654.321-00",
    "João Lima CPF/MF sob o nº 123.456.789-00/Ana Reis",
    "João Lima 123.456.789-00 Ana Reis 987.654.321-00",
    "João Lima RG 12.345.678-9 SSP/SP e Ana Reis",
    "João Lima RG nº 1234567 SSP SP, Ana Reis",
    "João Lima, RG 1234567/SSP/SP, OAB 123.456/SP/Ana Reis",
    "João Lima/CPF 123.456.789-00/Ana Reis",
    "João Lima OAB/SP 123.456 e Ana Reis",
    "João Lima (OAB/SP 123456) e Ana Reis",
    "João Lima inscrito no CPF sob o nº 123.456.789-00 e Ana Reis",
    "João Lima portador do RG 12.345.678-9 e inscrito no CPF 123.456.789-00; Ana Reis",
    "João Lima, portador(a) do RG nº 1.234.567 e do CPF nº 123.456.789-00, e Ana Reis",
    "João Lima brasileiro, casado, empresário, CPF 123.456.789-00; Ana Reis",
    "João Lima brasileiro casado e Ana Reis brasileira solteira",
    "João Lima C.P.F. nº 123.456.789-00 e Ana Reis",
    "João Lima CPF 123 456 789 00 e Ana Reis",
    "João Lima OAB-SP 123.456 e Ana Reis",
    "João Lima CNH 12345678901 e Ana Reis",
    "João Lima residente e domiciliado em Campinas, e Ana Reis",
    "João Lima contra Ana Reis",
    "João Lima em face de Ana Reis",
    "João Lima bem como Ana Reis",
    "João Lima, assim como Ana Reis",
    "João Lima junto com Ana Reis",
    "João Lima juntamente com Ana Reis",
    "João Lima c/c Ana Reis",
    "João Lima esposo de Ana Reis",
    "João Lima viúvo de Ana Reis",
    "João Lima, filho de Ana Reis",
    "João Lima sucessor de Ana Reis",
    "João Lima sucedido por Ana Reis",
    "João Lima, também conhecido como Ana Reis",
    "João Lima atual denominação de Ana Reis",
    "João Lima (antiga denominação Ana Reis)",
    "João Lima, nova denominação de Ana Reis",
    "João Lima nome fantasia Ana Reis",
    "João Lima incorporada por Ana Reis",
    "João Lima\tAna Reis",
    "João Lima \\ Ana Reis",
    "João Lima\\Ana Reis",
    "João Lima · Ana Reis",
    "João Lima * Ana Reis",
    "João Lima _ Ana Reis",
    "João Lima > Ana Reis",
    "João Lima v. Ana Reis",
    "João Lima. Ana Reis",
    "João Lima brasileiro. Ana Reis",
    "João Lima. Ana Reis.",
    "1.João Lima/Ana Reis",
    "1-João Lima/Ana Reis",
];

/// Each text with the company in it that must be compared under its own name.
const COMPANIES: &[(&str, &str)] = &[
    ("C&A; João Carlos Pereira", "c a"),
    ("Polo Ltda.; João Carlos Pereira", "polo"),
    (
        "Aurora Peças Ltda CNPJ 12.345.678/0001-90 e João Carlos Pereira",
        "aurora pecas",
    ),
    (
        "Comércio e Serviços Aurora Ltda CNPJ 12.345.678/0001-90 e João Carlos Pereira",
        "comercio e servicos aurora",
    ),
    ("Aurora Peças Ltda 12ABC34501DE35; João Carlos Pereira", "aurora pecas"),
    (
        "João Carlos Pereira representado por Filhos de Gandhi",
        "filhos de gandhi",
    ),
    ("João Carlos Pereira e sua esposa Filhos de Gandhi", "filhos de gandhi"),
    ("RG Transportes e João Carlos Pereira", "rg transportes"),
    (
        "João Carlos Pereira CPF 123.456.789-00 RG Transportes",
        "rg transportes",
    ),
    ("João Carlos Pereira CPF 123.456.789-00 - 123 Milhas", "123 milhas"),
    ("João Carlos Pereira CPF 123.456.789-00/C&A Modas", "c a modas"),
    ("João Carlos Pereira contra Café Brasileiro", "cafe brasileiro"),
    ("Ação Contra a Fome contra João Carlos Pereira", "acao contra a fome"),
    ("João Carlos Pereira. Café Brasileiro", "cafe brasileiro"),
    ("Café Brasileiro. João Carlos Pereira", "cafe brasileiro"),
    (
        "João Carlos Pereira 123.456.789-00 Portador Logística",
        "portador logistica",
    ),
    ("João Carlos Pereira e CPFL Energia", "cpfl energia"),
    ("CPFL Paulista, João Carlos Pereira", "cpfl paulista"),
    ("João Carlos Pereira CPF 123.456.789-00 e CPFL Energia", "cpfl energia"),
    ("João Carlos Pereira e CNH Industrial", "cnh industrial"),
    ("Igreja Filho de Deus e João Carlos Pereira", "igreja filho de deus"),
    (
        "Médico Residente Cursos, João Carlos Pereira",
        "medico residente cursos",
    ),
    (
        "João Carlos Pereira CPF 123.456.789-00 Sob Medida Móveis",
        "sob medida moveis",
    ),
    (
        "João Carlos Pereira bem como Mãe Terra Alimentos",
        "mae terra alimentos",
    ),
    (
        "João Carlos Pereira e Inventariante Dias Souza",
        "inventariante dias souza",
    ),
    ("Maria D'Ávila. João Carlos Pereira", "maria d avila"),
    ("Café Brasileiro, João Carlos Pereira", "cafe brasileiro"),
    (
        "Banco Brasileiro de Descontos e João Carlos Pereira",
        "banco brasileiro de descontos",
    ),
    ("Regina Casado e João Carlos Pereira", "regina casado"),
    ("Ação Contra a Fome e João Carlos Pereira", "acao contra a fome"),
    ("João V. Lima e João Carlos Pereira", "joao v lima"),
    ("Dr. Mauro Dias e João Carlos Pereira", "mauro dias"),
    ("Av. Brasil Alimentos e João Carlos Pereira", "av brasil alimentos"),
    ("Cia. Aurora e João Carlos Pereira", "cia aurora"),
    ("Ltda. Aurora e João Carlos Pereira", "ltda aurora"),
    ("123 Milhas e João Carlos Pereira", "123 milhas"),
    ("João Carlos Pereira e Polo Ltda.", "polo"),
    ("Capaz/João Carlos Pereira", "capaz"),
    ("C&A, João Carlos Pereira", "c a"),
    ("João Carlos Pereira/C&A", "c a"),
    ("C&A e João Carlos Pereira", "c a"),
    (
        "Transportes e Logística S.A.; João Carlos Pereira",
        "transportes e logistica",
    ),
    (
        "João Carlos Pereira e Transportes e Logística S.A.",
        "transportes e logistica",
    ),
    ("Transportes Ltda. & João Carlos Pereira", "transportes"),
    ("99 Tecnologia Ltda.; João Carlos Pereira", "99 tecnologia"),
    ("João Carlos Pereira e 99 Tecnologia Ltda.", "99 tecnologia"),
    ("João Carlos Pereira/99 Tecnologia Ltda.", "99 tecnologia"),
    ("99; João Carlos Pereira", "99"),
    ("X; João Carlos Pereira", "x"),
    ("Oi S/A/João Carlos Pereira", "oi"),
    ("Oi S/A / João Carlos Pereira", "oi"),
    ("Oi S / A; João Carlos Pereira", "oi"),
    ("Reis & Lima, João Carlos Pereira", "reis lima"),
    ("Souza & Cia/João Carlos Pereira", "souza cia"),
    (
        "Aurora - Comércio de Peças; João Carlos Pereira",
        "aurora comercio de pecas",
    ),
    ("1º Ofício de Notas; João Carlos Pereira", "1o oficio de notas"),
    ("Casa da Mulher e João Carlos Pereira", "casa da mulher"),
    ("Maria-José Dias/João Carlos Pereira", "maria jose dias"),
    ("João Lima Filho e João Carlos Pereira", "joao lima filho"),
    ("Espólio de João Lima e João Carlos Pereira", "espolio de joao lima"),
];

/// Each text with the names that must be compared. A missing one would be a wrong "no conflict".
#[test]
fn finds_everybody_in_the_lists_that_lawyers_write() {
    let both = ["joao lima", "ana reis"];
    for text in LISTS {
        let found = party_names(text, None);
        for name in both {
            assert!(
                found.iter().any(|key| key == name),
                "{text:?} without {name}: {found:?}"
            );
        }
    }
}

#[test]
fn keeps_the_short_and_the_common_names_of_companies() {
    for (text, name) in COMPANIES {
        let found = party_names(text, None);
        for name in [name, "joao carlos pereira"] {
            assert!(
                found.iter().any(|key| key == name),
                "{text:?} without {name}: {found:?}"
            );
        }
    }
}

#[test]
fn one_name_stays_one_name() {
    for whole in [
        "Maria Meireles",
        "Oi S/A",
        "Oi S / A",
        "Oi S/A.",
        "C&A",
        "Maria-José Dias",
        "João E. Lima",
        "João X. Lima",
        "Processo 0001234-56.2026",
        "CNPJ 12.345.678/0001-90",
        "Casa da Mulher",
        "João Lima Filho",
    ] {
        assert!(parts(whole).is_empty(), "{whole}: {:?}", parts(whole));
    }
    assert_eq!(party_names("Maria", Some("chave".into())), ["chave"]);
}

#[test]
fn a_part_that_is_nobody_or_half_of_a_company_is_left_out() {
    assert_eq!(parts("João Lima e outros"), ["joao lima"]);
    assert_eq!(parts("João Lima e outros (3)"), ["joao lima e outros", "joao lima"]);
    assert_eq!(parts("João Lima; não identificado"), ["joao lima"]);
    assert_eq!(parts("Silva e Filhos Ltda."), ["silva"]);
    assert_eq!(parts("Souza & Cia"), ["souza"]);
    assert_eq!(parts("Aurora Comércio e Serviços ME"), ["aurora comercio"]);
    assert_eq!(
        parts("Comércio e Serviços Aurora Ltda; João Lima"),
        ["comercio e servicos aurora", "servicos aurora", "joao lima"]
    );
    for nobody in ["-", "Ltda.", "Outros", "Não informado", "N/A"] {
        assert!(party_names(nobody, None).is_empty(), "{nobody}");
    }
}

#[test]
fn no_name_of_a_long_list_is_dropped() {
    for separator in ["; ", ", ", " e "] {
        let people: Vec<_> = (0..40).map(|n| format!("Pessoa{n}")).collect();
        let names = party_names(&people.join(separator), None);
        assert!(
            people.iter().all(|person| names.contains(&person.to_lowercase())),
            "{separator}"
        );
        assert!(names.len() <= 1 + 3 * people.len());
    }
}

#[test]
fn a_title_is_taken_off_a_text_that_is_one_name() {
    for (text, person) in [
        ("Espólio de João Lima", "joao lima"),
        ("Espólio do Sr. João Lima", "joao lima"),
        ("Massa falida de Aurora Peças Ltda", "aurora pecas"),
        ("Sr. João Lima", "joao lima"),
        ("Dra. Ana Reis", "ana reis"),
        ("Herdeiros de Ana Reis", "ana reis"),
    ] {
        assert_eq!(
            party_names(text, None),
            [normalize_name(text), person.to_owned()],
            "{text}"
        );
        assert_eq!(person_names(normalize_name(text)), party_names(text, None), "{text}");
    }
    assert_eq!(person_names("joao lima".into()), ["joao lima"]);
}

/// A stored text that panics would stop every check of the firm.
#[test]
fn no_text_panics() {
    const PIECES: &str = "João|Lima.|Ana|CPF|CNPJ|RG|OAB/SP|123.456.789-00|12.345.678/0001-90|99|1)|2.|1.João/Ana|a)|(|)|/|\\|\
        &|+|-|–|.|,|;|:|·|*|_|>|\t|\n|\u{301}|\u{301}\u{303}|\u{200b}|\u{a0}|ª|nº|İ|ß|ﬁ|😀|e|ou|x|v.|V.|c/|c/c|s/m|S/A|Ltda.|de|do|\
        Filhos|sua|seu|esposa|sócio|contra|casado|filho|inscrito|portador|representado|representado(a)|por|Espólio|Sr.|SSP/SP";
    for text in ["/e \u{301} ", "Ana \u{301}", "\u{301}", "\u{301}) Ana", "CPF \u{301}"] {
        party_names(text, None);
    }
    let pieces: Vec<_> = PIECES.split('|').chain(["|"]).collect();
    // xorshift with a fixed seed: the same texts in every run.
    let mut random = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = |below: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random >> 33) as usize % below
    };
    for _ in 0..6_000 {
        let count = 1 + next(8);
        let text: String = (0..count)
            .map(|_| format!("{}{}", pieces[next(pieces.len())], ["", " "][next(2)]))
            .collect();
        let names = party_names(&text, None);
        assert!(names.iter().all(|name| !name.is_empty()), "{text:?}: {names:?}");
    }
}
