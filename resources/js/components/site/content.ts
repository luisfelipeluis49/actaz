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

// Placeholder copy present in the Figma inner-page heroes.
export const heroLorem =
    'Lorem ipsum dolor sit amet consectetur. Commodo pulvinar molestie pellentesque urna libero velit porta. Velit pellentesque hac gravida pellentesque est semper. Duis lectus gravida';
