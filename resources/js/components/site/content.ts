// Copy for the institutional website, taken verbatim from the Figma file
// z2gTtWLnKpaiJVD2WhbQLc ("Gammaro & Gonçalves – Site Institucional").

export const firm = {
    name: 'Gammaro & Gonçalves',
    legalName: 'Gammaro & Gonçalves Sociedade de Advogados',
    tagline: 'Soluções estratégicas para o seu sucesso empresarial',
    phone: '(11) 97272 - 8282',
    phoneHref: 'tel:+5511972728282',
    email: 'contato@gammaroegoncalves.com.br',
    addressShort: 'Av. Ibirapuera, 2907 - São Paulo/SP',
    addressFull: 'Av. Ibirapuera, 2907 Conj. 1315 | São Paulo/SP 04029-200',
    hours: '09:00 - 18:00',
};

export type NavKey = 'home' | 'escritorio' | 'atuacao' | 'clientes' | 'contato' | 'agendamento';

export const mainNav: { key: NavKey; label: string; href: string }[] = [
    { key: 'home', label: 'Home', href: '/' },
    { key: 'escritorio', label: 'Escritório', href: '/escritorio' },
    { key: 'atuacao', label: 'Atuação', href: '/atuacao' },
    { key: 'clientes', label: 'Clientes', href: '/clientes' },
    { key: 'contato', label: 'Contato', href: '/contato' },
];

export const practiceAreas = [
    { slug: 'direito-empresarial', title: 'Direito Empresarial' },
    { slug: 'direito-do-trabalho', title: 'Direito do Trabalho' },
    { slug: 'direito-tributario', title: 'Direito Tributário' },
    { slug: 'direito-societario', title: 'Direito Societário' },
    { slug: 'recuperacao-judicial-e-falencia', title: 'Recuperação Judicial e Falência' },
    { slug: 'direito-do-consumidor', title: 'Direito do Consumidor' },
    { slug: 'direito-imobiliario', title: 'Direito Imobiliário' },
    { slug: 'direito-administrativo', title: 'Direito Administrativo' },
] as const;

export const areaHref = (slug: string) => `/atuacao/${slug}`;

export const teamIntro =
    'Nossa equipe de advogados é preparada para oferecer o melhor para os clientes, trabalhando de forma coordenada entre as diversas áreas do direito para suprir integralmente as necessidades jurídicas das empresas.';

// Inner-page hero copy. Figma has Lorem ipsum placeholders here; the owner asked for real text (2026-12-02).
export const heroText = {
    escritorio:
        'Uma equipe dedicada à advocacia empresarial, que une conhecimento técnico, ética e proximidade para acompanhar cada cliente em suas decisões.',
    atuacao:
        'Atuamos de forma integrada nas principais áreas do direito empresarial, com soluções preventivas e contenciosas alinhadas aos objetivos de cada negócio.',
    atuacaoDetalhe:
        'Conheça como trabalhamos nesta área: análise cuidadosa do caso, estratégia jurídica clara e acompanhamento próximo em cada etapa.',
    agendamento:
        'Escolha a área, a data e o horário de sua preferência. Nossa equipe confirmará o atendimento pelo telefone ou e-mail informado.',
    contato:
        'Fale com a nossa equipe por telefone, e-mail ou pelo formulário abaixo. Respondemos às mensagens durante o horário de atendimento.',
    privacidade:
        'Saiba como o escritório usa os dados que você envia pelo site e quais serviços externos são carregados nas páginas.',
} as const;
