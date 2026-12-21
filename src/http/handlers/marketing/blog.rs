/// One published article. The text lives in `resources/js/components/marketing/blog/posts/`;
/// slug, title and description here must match it (tests/marketing-site.test.mjs checks).
pub struct BlogPost {
    pub slug: &'static str,
    pub title: &'static str,
    pub description: &'static str,
}

pub const BLOG_POSTS: [BlogPost; 7] = [
    BlogPost {
        slug: "prazos-processuais-nao-devem-ser-calculados-por-ia",
        title: "Por que prazos processuais não devem ser calculados por IA",
        description: "Dias úteis, feriados locais e suspensões de expediente: como um motor de regras conta prazos com o calendário de cada tribunal, e por que isso precisa ser verificável.",
    },
    BlogPost {
        slug: "como-responder-a-um-pedido-de-titular-dentro-do-prazo",
        title: "Como responder a um pedido de titular dentro do prazo",
        description: "Identificação, exportação e anonimização com dupla aprovação, passo a passo, para o escritório que recebe um pedido com base na LGPD.",
    },
    BlogPost {
        slug: "djen-djes-e-domicilio-judicial-de-onde-vem-as-intimacoes",
        title: "DJEN, DJEs e Domicílio Judicial: de onde vêm as intimações",
        description: "O que cada fonte publica, o que muda na contagem do prazo e como organizar a triagem da equipe para que nenhuma intimação fique sem dono.",
    },
    BlogPost {
        slug: "agentes-que-citam-fontes-e-descartam-o-que-nao-confere",
        title: "Agentes que citam fontes e descartam o que não confere",
        description: "Bases oficiais, verificação de citações e aprovação humana: o que um agente de IA precisa ter para trabalhar dentro de um escritório de advocacia.",
    },
    BlogPost {
        slug: "segredo-de-justica-dentro-do-software-do-escritorio",
        title: "Segredo de justiça dentro do software do escritório",
        description: "Criptografia, visibilidade restrita e registro de cada acesso: como o sigilo do processo se traduz em controles concretos dentro do sistema.",
    },
    BlogPost {
        slug: "honorarios-de-sucumbencia-do-registro-ao-repasse",
        title: "Honorários de sucumbência: do registro ao repasse",
        description: "Do acordo de honorários ao título recebido e dividido: como registrar a sucumbência para que ela não se perca entre o processo e o financeiro.",
    },
    BlogPost {
        slug: "taxa-de-exito-com-os-dados-do-proprio-escritorio",
        title: "Taxa de êxito com os dados do próprio escritório",
        description: "Por área, tribunal e responsável, com grupos pequenos ocultados: como medir resultado sem tirar conclusões de amostras que não dizem nada.",
    },
];

pub fn find_post(slug: &str) -> Option<&'static BlogPost> {
    BLOG_POSTS.iter().find(|post| post.slug == slug)
}
