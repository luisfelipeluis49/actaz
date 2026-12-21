use laravel::head::{self, Head};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::blog::{BLOG_POSTS, BlogPost, find_post};
use super::contact::MARKETING_CONTACT_FLASH_KEY;
use crate::config::site::Site;

const SITEMAP_PATHS: [&str; 8] = [
    "/",
    "/produtos",
    "/solucoes",
    "/clientes",
    "/seguranca",
    "/blog",
    "/empresa",
    "/contato",
];

struct MarketingMeta {
    component: &'static str,
    path: &'static str,
    page_type: &'static str,
    title: &'static str,
    description: &'static str,
    og_image: &'static str,
    og_image_alt: &'static str,
    breadcrumb_label: Option<&'static str>,
}

const HOME_META: MarketingMeta = MarketingMeta {
    component: "Marketing/Home",
    path: "/",
    page_type: "home",
    title: "ERP jurídico em nuvem para escritórios de advocacia",
    description: "ERP jurídico em nuvem para escritórios brasileiros: prazos determinísticos (Art. 219 CPC), publicações DJEN, CRM, financeiro, GED e sigilo por padrão.",
    og_image: "/images/marketing/og-home.jpg",
    og_image_alt: "ActaZ — ERP jurídico em nuvem para escritórios de advocacia brasileiros",
    breadcrumb_label: None,
};

const SEGURANCA_META: MarketingMeta = MarketingMeta {
    component: "Marketing/Seguranca",
    path: "/seguranca",
    page_type: "seguranca",
    title: "Segurança, sigilo e LGPD",
    description: "Isolamento por escritório, processos em segredo de justiça criptografados (Art. 189 CPC), prazos determinísticos e auditoria imutável no ActaZ.",
    og_image: "/images/marketing/og-seguranca.jpg",
    og_image_alt: "Segurança, sigilo processual e conformidade LGPD no ActaZ",
    breadcrumb_label: Some("Segurança"),
};

const PRODUTOS_META: MarketingMeta = MarketingMeta {
    component: "Marketing/Produtos",
    path: "/produtos",
    page_type: "produtos",
    title: "Produtos: Jurídico, CRM e Administrativo",
    description: "Prazos, publicações, CRM, financeiro, agentes de IA revisáveis, cofre, peticionamento assistido e portal do cliente em um só sistema para escritórios de advocacia.",
    og_image: "/images/marketing/og-produtos.jpg",
    og_image_alt: "Módulos do ActaZ: prazos, publicações, CRM, financeiro, cofre e agentes de IA para escritórios de advocacia",
    breadcrumb_label: Some("Produtos"),
};

const SOLUCOES_META: MarketingMeta = MarketingMeta {
    component: "Marketing/Solucoes",
    path: "/solucoes",
    page_type: "solucoes",
    title: "Soluções por porte, área e equipe",
    description: "Do advogado autônomo ao escritório com várias áreas: planos sob consulta, ferramentas por área de atuação e rotinas de cada equipe no ActaZ.",
    og_image: "/images/marketing/og-solucoes.jpg",
    og_image_alt: "ActaZ para cada porte de escritório, área de atuação e equipe, com planos sob consulta",
    breadcrumb_label: Some("Soluções"),
};

const CLIENTES_META: MarketingMeta = MarketingMeta {
    component: "Marketing/Clientes",
    path: "/clientes",
    page_type: "clientes",
    title: "Escritórios fundadores",
    description: "O ActaZ está entrando em produção com um grupo pequeno de escritórios fundadores, com implantação acompanhada e canal direto com o produto.",
    og_image: "/images/marketing/og-clientes.jpg",
    og_image_alt: "Escritórios fundadores do ActaZ, com implantação acompanhada e canal direto com o produto",
    breadcrumb_label: Some("Clientes"),
};

const BLOG_META: MarketingMeta = MarketingMeta {
    component: "Marketing/Blog",
    path: "/blog",
    page_type: "blog",
    title: "Blog: prática jurídica explicada com método",
    description: "Guias sobre prazos processuais, publicações, LGPD, sigilo, honorários e gestão para escritórios de advocacia, escritos pela equipe do ActaZ.",
    og_image: BLOG_OG_IMAGE,
    og_image_alt: BLOG_OG_IMAGE_ALT,
    breadcrumb_label: Some("Blog"),
};
const BLOG_OG_IMAGE: &str = "/images/marketing/og-blog.jpg";
const BLOG_OG_IMAGE_ALT: &str =
    "Blog do ActaZ: guias sobre prazos, publicações, LGPD e gestão para escritórios de advocacia";

const EMPRESA_META: MarketingMeta = MarketingMeta {
    component: "Marketing/Empresa",
    path: "/empresa",
    page_type: "empresa",
    title: "Empresa: software jurídico com rigor",
    description: "Conheça os princípios do ActaZ e as doze etapas já entregues do sistema: regras antes de IA, decisão do advogado e promessas honestas.",
    og_image: "/images/marketing/og-empresa.jpg",
    og_image_alt: "Princípios e etapas entregues do ActaZ, software jurídico feito com rigor",
    breadcrumb_label: Some("Empresa"),
};

const CONTATO_META: MarketingMeta = MarketingMeta {
    component: "Marketing/Contato",
    path: "/contato",
    page_type: "contato",
    title: "Solicite uma demonstração",
    description: "Solicite uma demonstração do ActaZ com dados fictícios e receba uma proposta sob consulta para o seu escritório de advocacia.",
    og_image: "/images/marketing/og-contato.jpg",
    og_image_alt: "Solicite uma demonstração do ActaZ para o seu escritório",
    breadcrumb_label: Some("Contato"),
};

const ALL_METAS: [&MarketingMeta; 8] = [
    &HOME_META,
    &PRODUTOS_META,
    &SOLUCOES_META,
    &CLIENTES_META,
    &SEGURANCA_META,
    &BLOG_META,
    &EMPRESA_META,
    &CONTATO_META,
];

pub async fn home(_request: Request) -> laravel::Result<Page> {
    render_marketing_page(&HOME_META, None)
}

pub async fn seguranca(_request: Request) -> laravel::Result<Page> {
    render_marketing_page(&SEGURANCA_META, None)
}

pub async fn produtos(_request: Request) -> laravel::Result<Page> {
    render_marketing_page(&PRODUTOS_META, None)
}

pub async fn solucoes(_request: Request) -> laravel::Result<Page> {
    render_marketing_page(&SOLUCOES_META, None)
}

pub async fn clientes(_request: Request) -> laravel::Result<Page> {
    render_marketing_page(&CLIENTES_META, None)
}

pub async fn blog(_request: Request) -> laravel::Result<Page> {
    render_marketing_page(&BLOG_META, None)
}

/// One article; an unknown slug is a 404.
pub async fn blog_post(Params(slug): Params<String>, _request: Request) -> laravel::Result<Page> {
    let post = find_post(&slug).ok_or_else(|| laravel::abort(404))?;
    render_blog_post(post)
}

/// The old resources page became the blog; the URL keeps working for links and search engines.
pub async fn recursos(_request: Request) -> laravel::Result<Response> {
    Ok(Redirect::to("/blog").permanent().into_response())
}

pub async fn empresa(_request: Request) -> laravel::Result<Page> {
    render_marketing_page(&EMPRESA_META, None)
}

/// Plans now live on `/solucoes`; the old URL keeps working for links and search engines.
pub async fn planos(_request: Request) -> laravel::Result<Response> {
    Ok(Redirect::to("/solucoes").permanent().into_response())
}

pub async fn contato(request: Request) -> laravel::Result<Page> {
    let flash = contact_flash(&request);
    render_marketing_page(&CONTATO_META, Some(flash))
}

pub async fn sitemap(_request: Request) -> laravel::Result<Response> {
    let config = laravel::config();
    let site = config.section::<Site>();
    let origin = xml_escape(&canonical_origin()?);
    let posts = BLOG_POSTS.iter().map(|post| format!("/blog/{}", post.slug));
    let urls: String = SITEMAP_PATHS
        .iter()
        .map(|path| (*path).to_owned())
        .chain(posts)
        .map(|path| format!("<url><loc>{origin}{path}</loc></url>"))
        .collect();
    let response = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{urls}</urlset>"
    )
    .with_header("content-type", "application/xml; charset=utf-8");
    if site.marketing_allow_indexing() {
        Ok(response)
    } else {
        Ok(response.with_header("x-robots-tag", "noindex, nofollow"))
    }
}

const LLMS_INTRO: &str = "# ActaZ\n\n> ERP jurídico em nuvem para escritórios de advocacia brasileiros.\n\nO ActaZ reúne prazos determinísticos (Art. 219 CPC), publicações do DJEN, CRM, financeiro e GED em um só sistema, com isolamento por escritório e sigilo por padrão. Agentes de IA sugerem e o advogado decide. O ActaZ é uma ferramenta de gestão e não presta serviços jurídicos. Os planos são sob consulta.\n\n## Páginas\n\n";

/// `llms.txt` (llmstxt.org): a plain-text map of the public marketing pages for language-model crawlers.
pub async fn llms(_request: Request) -> laravel::Result<Response> {
    let config = laravel::config();
    let site = config.section::<Site>();
    let origin = canonical_origin()?;
    let mut body = LLMS_INTRO.to_owned();
    for meta in ALL_METAS {
        body.push_str(&format!(
            "- [{}]({origin}{}): {}\n",
            meta.title, meta.path, meta.description
        ));
    }
    for post in &BLOG_POSTS {
        body.push_str(&format!(
            "- [{}]({origin}/blog/{}): {}\n",
            post.title, post.slug, post.description
        ));
    }
    let response = body.with_header("content-type", "text/plain; charset=utf-8");
    if site.marketing_allow_indexing() {
        Ok(response)
    } else {
        Ok(response.with_header("x-robots-tag", "noindex, nofollow"))
    }
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub async fn robots(_request: Request) -> laravel::Result<Response> {
    let config = laravel::config();
    let site = config.section::<Site>();
    let body = if site.marketing_allow_indexing() {
        let origin = canonical_origin()?;
        format!("User-agent: *\nAllow: /\nSitemap: {origin}/sitemap.xml\n")
    } else {
        "User-agent: *\nDisallow: /\n".to_owned()
    };
    Ok(body.with_header("content-type", "text/plain; charset=utf-8"))
}

fn render_marketing_page(meta: &MarketingMeta, contact_flash: Option<Option<Value>>) -> laravel::Result<Page> {
    let config = laravel::config();
    let site = config.section::<Site>();
    let origin = canonical_origin()?;
    let mut seo = build_seo(meta, &origin);
    if let Some(token) = site.google_site_verification() {
        seo["googleSiteVerification"] = json!(token);
    }
    head::merge(Head::new().exact_title(format!("{} | ActaZ", meta.title)));

    let page: Page = match contact_flash {
        Some(flash) => inertia::render(meta.component, props! { seo, origin, contactFlash => flash }),
        None => inertia::render(meta.component, props! { seo, origin }),
    };

    if site.marketing_allow_indexing() {
        Ok(page)
    } else {
        Ok(page.with_header("x-robots-tag", "noindex, nofollow"))
    }
}

fn render_blog_post(post: &BlogPost) -> laravel::Result<Page> {
    let config = laravel::config();
    let site = config.section::<Site>();
    let origin = canonical_origin()?;
    let canonical_url = format!("{origin}/blog/{}", post.slug);
    let seo = json!({
        "title": post.title,
        "description": post.description,
        "canonicalUrl": canonical_url,
        "ogImageUrl": format!("{origin}{BLOG_OG_IMAGE}"),
        "ogImageAlt": BLOG_OG_IMAGE_ALT,
        "pageType": "artigo",
        "breadcrumbs": [
            { "name": "Início", "url": format!("{origin}/") },
            { "name": "Blog", "url": format!("{origin}/blog") },
            { "name": post.title, "url": canonical_url },
        ],
    });
    head::merge(Head::new().exact_title(format!("{} | ActaZ", post.title)));
    let page: Page = inertia::render("Marketing/BlogPost", props! { seo, origin, slug => post.slug });
    if site.marketing_allow_indexing() {
        Ok(page)
    } else {
        Ok(page.with_header("x-robots-tag", "noindex, nofollow"))
    }
}

fn build_seo(meta: &MarketingMeta, origin: &str) -> Value {
    let canonical_url = format!("{origin}{}", meta.path);
    let mut breadcrumbs = vec![json!({ "name": "Início", "url": format!("{origin}/") })];
    if let Some(label) = meta.breadcrumb_label {
        breadcrumbs.push(json!({ "name": label, "url": canonical_url }));
    }
    json!({
        "title": meta.title,
        "description": meta.description,
        "canonicalUrl": canonical_url,
        "ogImageUrl": format!("{origin}{}", meta.og_image),
        "ogImageAlt": meta.og_image_alt,
        "pageType": meta.page_type,
        "breadcrumbs": breadcrumbs,
    })
}

fn canonical_origin() -> laravel::Result<String> {
    let config = laravel::config();
    config
        .section::<Site>()
        .marketing_origin()
        .ok_or_else(|| laravel::abort(404))
}

fn contact_flash(request: &Request) -> Option<Value> {
    let message = request
        .session()
        .ok()
        .and_then(|session| session.get::<String>(MARKETING_CONTACT_FLASH_KEY))?;
    Some(json!({ "status": "sent", "message": message }))
}
