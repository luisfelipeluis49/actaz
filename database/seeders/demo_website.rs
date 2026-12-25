//! The published content of the demo firm, from its Figma file `z2gTtWLnKpaiJVD2WhbQLc`. The texts of its designed pages
//! are in `resources/js/components/site/demo/`. No other firm gets any of it (ADR 0091).

use crate::models::{DemoWebsite, PublicSiteContent};

const TEAM_INTRO: &str = "\
Nossa equipe de advogados é preparada para oferecer o melhor para os clientes, trabalhando de forma coordenada entre as \
diversas áreas do direito para suprir integralmente as necessidades jurídicas das empresas.";

const ASSISTANT_KNOWLEDGE: &str = "\
Gammaro & Gonçalves Sociedade de Advogados é um escritório de advocacia com visão de negócios e foco em \
resultados, especializado em desenvolver soluções personalizadas para empresas de diversos segmentos da \
economia nacional. A equipe trabalha de forma coordenada entre as diversas áreas do direito para suprir \
integralmente as necessidades jurídicas das empresas.
Missão: atuar como parceiros estratégicos, oferecendo soluções jurídicas integrais que combinam conhecimento \
técnico e visão de negócios, com atendimento personalizado e proativo.
Visão: ser referência em direito empresarial no Brasil, liderando a inovação em tecnologia e processos.
Valores: integridade, transparência, excelência e satisfação total dos clientes.

SERVIÇOS E DIFERENCIAIS
- Investigação de fraudes e irregularidades; sindicâncias internas com imparcialidade e segurança.
- Otimização de processos para aumentar a produtividade e reduzir custos.
- Sistema virtual com senha individual: clientes acompanham andamentos e cópias processuais online.
- Processos digitais; cópias podem ser solicitadas por e-mail.
- Boletins diários com notícias e decisões judiciais relevantes para empresas.";

/// In the order of the design: its home page and footer show the first four.
const PRACTICE_AREAS: [&str; 8] = [
    "direito-empresarial",
    "direito-do-trabalho",
    "direito-tributario",
    "direito-societario",
    "recuperacao-judicial-e-falencia",
    "direito-do-consumidor",
    "direito-imobiliario",
    "direito-administrativo",
];

pub(super) fn content() -> PublicSiteContent {
    PublicSiteContent {
        revision: 0,
        phone: Some("+5511972728282".to_owned()),
        email: Some("contato@gammaroegoncalves.com.br".to_owned()),
        address: Some("Av. Ibirapuera, 2907 Conj. 1315 | São Paulo/SP 04029-200".to_owned()),
        office_hours: Some("09:00 - 18:00".to_owned()),
        practice_areas: PRACTICE_AREAS.map(str::to_owned).to_vec(),
        lawyers: Vec::new(),
        demo: Some(DemoWebsite {
            legal_name: "Gammaro & Gonçalves Sociedade de Advogados".to_owned(),
            tagline: "Soluções estratégicas para o seu sucesso empresarial".to_owned(),
            closing_title: "soluções personalizadas para empresas".to_owned(),
            team_intro: TEAM_INTRO.to_owned(),
            assistant_knowledge: ASSISTANT_KNOWLEDGE.to_owned(),
        }),
    }
}
