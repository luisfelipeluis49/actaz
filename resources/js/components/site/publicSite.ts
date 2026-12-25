import { usePage } from '@inertiajs/react';

/** What the firm of the host has published (`services/public_site` on the server). Nothing here has a default text. */
export interface PublicSite {
    name: string;
    initials: string;
    /** The switch "Site público". Off, only the privacy notice is left. */
    enabled: boolean;
    phone: { number: string; text: string } | null;
    email: string | null;
    address: string | null;
    office_hours: string | null;
    practice_areas: PublicArea[];
    lawyers: { name: string; registration: string }[];
    has_office: boolean;
    /** Only the demo firm has it: the texts of the pages that were designed for it. */
    demo: { legal_name: string; tagline: string; closing_title: string; team_intro: string } | null;
}

export interface PublicArea {
    slug: string;
    title: string;
    summary: string;
}

const NOTHING_PUBLISHED: PublicSite = {
    name: 'Escritório de advocacia',
    initials: '',
    enabled: true,
    phone: null,
    email: null,
    address: null,
    office_hours: null,
    practice_areas: [],
    lawyers: [],
    has_office: false,
    demo: null,
};

export function usePublicSite(): PublicSite {
    return usePage<{ site?: PublicSite }>().props.site ?? NOTHING_PUBLISHED;
}

export type NavKey = 'home' | 'escritorio' | 'atuacao' | 'clientes' | 'contato' | 'agendamento';

export const PORTAL_PATH = '/portal/entrar';
export const areaHref = (slug: string) => `/atuacao/${slug}`;

/** The main menu. A page without content does not exist, so it has no entry. */
export function mainNav(site: PublicSite): { key: NavKey; label: string; href: string }[] {
    return [
        { key: 'home', label: 'Home', href: '/', shown: true },
        { key: 'escritorio', label: 'Escritório', href: '/escritorio', shown: site.has_office },
        { key: 'atuacao', label: 'Atuação', href: '/atuacao', shown: site.practice_areas.length > 0 },
        { key: 'clientes', label: 'Clientes', href: '/clientes', shown: true },
        { key: 'contato', label: 'Contato', href: '/contato', shown: true },
    ].filter((item) => item.shown) as { key: NavKey; label: string; href: string }[];
}
