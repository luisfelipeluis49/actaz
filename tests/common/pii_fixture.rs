//! Synthetic pt-BR fixture for the PII redaction gate (#213). Every identifier is made up: the CPF, CNPJ and
//! CNJ numbers carry valid check digits generated from random digits, and the phone numbers use assigned
//! DDDs with invented subscriber numbers. No real person, firm or case.
#![allow(dead_code)]

pub struct Positive {
    pub text: &'static str,
    pub value: &'static str,
}

pub const CPF: &[Positive] = &[
    Positive {
        text: "O cliente José Exemplo, CPF 526.018.159-06, mora em São Paulo.",
        value: "526.018.159-06",
    },
    Positive {
        text: "CPF: 083.016.613-05.",
        value: "083.016.613-05",
    },
    Positive {
        text: "Documentos (186.091.390-34) anexados.",
        value: "186.091.390-34",
    },
    Positive {
        text: "cpf 99603082430 informado sem máscara",
        value: "99603082430",
    },
    Positive {
        text: "Autor: 628.194.821-12; réu: outro.",
        value: "628.194.821-12",
    },
    Positive {
        text: "Titular 993.518.190-19\nTelefone fixo na ficha",
        value: "993.518.190-19",
    },
];

pub const CNPJ: &[Positive] = &[
    Positive {
        text: "Empresa Exemplo Ltda, CNPJ 93.786.579/7543-07, matriz.",
        value: "93.786.579/7543-07",
    },
    Positive {
        text: "CNPJ: 23.194.875/7491-60.",
        value: "23.194.875/7491-60",
    },
    Positive {
        text: "Filial (18.625.276/0189-25) em Campinas.",
        value: "18.625.276/0189-25",
    },
    Positive {
        text: "cnpj sem máscara 55597971147170 no contrato",
        value: "55597971147170",
    },
];

pub const CNJ: &[Positive] = &[
    Positive {
        text: "Processo 1017865-10.2023.8.26.0100 em andamento.",
        value: "1017865-10.2023.8.26.0100",
    },
    Positive {
        text: "Autos nº 5194350-89.2023.8.19.0001, 3ª Vara.",
        value: "5194350-89.2023.8.19.0001",
    },
    Positive {
        text: "Ver (9696329-54.2023.8.13.0024).",
        value: "9696329-54.2023.8.13.0024",
    },
    Positive {
        text: "Recurso no 7476612-08.2023.8.07.0003.",
        value: "7476612-08.2023.8.07.0003",
    },
    Positive {
        text: "Número sem máscara 10178651020238260100 citado",
        value: "10178651020238260100",
    },
];

pub const OAB: &[Positive] = &[
    Positive {
        text: "Advogada Ana Exemplo, OAB/SP 123.456, assina.",
        value: "OAB/SP 123.456",
    },
    Positive {
        text: "Dr. Beto, OAB 123456/SP.",
        value: "OAB 123456/SP",
    },
    Positive {
        text: "OAB-RJ nº 98765 constituído.",
        value: "OAB-RJ nº 98765",
    },
    Positive {
        text: "inscrição oab/mg 12345A suplementar",
        value: "oab/mg 12345A",
    },
    Positive {
        text: "OAB/DF n.º 4321.",
        value: "OAB/DF n.º 4321",
    },
    Positive {
        text: "OAB SP 54321 e outro",
        value: "OAB SP 54321",
    },
];

pub const EMAIL: &[Positive] = &[
    Positive {
        text: "Escreva para joao.silva@exemplo.com.br hoje.",
        value: "joao.silva@exemplo.com.br",
    },
    Positive {
        text: "contato+lead@escritorio-exemplo.adv.br",
        value: "contato+lead@escritorio-exemplo.adv.br",
    },
    Positive {
        text: "De: <maria_s@ex.com> Para: outro",
        value: "maria_s@ex.com",
    },
    Positive {
        text: "e-mail: a.b@ex.com.",
        value: "a.b@ex.com",
    },
];

pub const PHONE: &[Positive] = &[
    Positive {
        text: "Fone (11) 99987-6543 para recados.",
        value: "(11) 99987-6543",
    },
    Positive {
        text: "WhatsApp +55 11 99987-6543.",
        value: "+55 11 99987-6543",
    },
    Positive {
        text: "Fixo 11 3234-5678 comercial",
        value: "11 3234-5678",
    },
    Positive {
        text: "Cel (21)98765-4321",
        value: "(21)98765-4321",
    },
    Positive {
        text: "tel 11999876543 anotado",
        value: "11999876543",
    },
    Positive {
        text: "Ligar (55) 3234-5678.",
        value: "(55) 3234-5678",
    },
];

/// Near misses: look like an identifier but fail a check digit, a section list or the keyword rule.
pub const NEGATIVES: &[(&str, &str)] = &[
    ("CPF", "CPF 526.018.159-07 com dígito errado"),
    ("CPF", "sequência 111.111.111-11 repetida"),
    ("CPF", "ficha 123.456.789-00"),
    ("CPF", "protocolo 526018159061 longo demais"),
    ("CNPJ", "CNPJ 93.786.579/7543-08 com dígito errado"),
    ("CNPJ", "zeros 00.000.000/0000-00"),
    ("CNJ", "Processo 1017865-11.2023.8.26.0100 dígito errado"),
    ("CNJ", "Processo 1017865-10.2023.8.26 incompleto"),
    ("OAB", "A OAB aprovou a medida."),
    ("OAB", "OAB/XX 12345 seção inexistente"),
    ("OAB", "número 123456/SP sem a palavra OAB"),
    ("OAB", "Conselho da OAB/SP deliberou"),
    ("EMAIL", "enviar para joao@ depois"),
    ("EMAIL", "caixa @exemplo sem usuário"),
    ("EMAIL", "joao@localhost interno"),
    ("EMAIL", "o preço é 10@2 por unidade"),
    ("PHONE", "Nº 11 0000-0000 inválido"),
    ("PHONE", "DDD 10 99987-6543 inexistente"),
    ("PHONE", "Data 2026-12-10 e prazo de 15 dias"),
    ("PHONE", "Valor R$ 1.234,56 e Lei 8.906/1994, art. 219 do CPC"),
    ("PHONE", "Vara 3 e 1/2/2026"),
];
