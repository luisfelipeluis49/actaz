import { flattenNavItems, type NavLink, type NavSection } from './nav';

/** Screens whose address does not start with the address of the list they belong to. */
const PARENTS: Array<[prefix: string, listHref: string]> = [
    ['/erp/juridico/cases', '/erp/juridico/processos'],
    ['/erp/juridico/reconciliacao-cadernos', '/erp/juridico/publicacoes'],
    ['/erp/juridico/vencimentos', '/erp/juridico/prazos'],
    ['/erp/crm/clientes', '/erp/crm/contacts'],
    ['/erp/crm/oportunidades', '/erp/crm/funil'],
    ['/erp/crm/propostas', '/erp/crm/funil'],
    ['/adm/eliminacao-documentos', '/erp/juridico/documentos'],
];

const HOME = '/erp';

const isUnder = (path: string, prefix: string) => path === prefix || path.startsWith(`${prefix}/`);

/** Every ERP address starts with `/erp`, so the home link only matches itself. */
const matches = (path: string, href: string) => (href === HOME ? path === HOME : isUnder(path, href));

export type Place = {
    section: NavSection;
    link: NavLink;
    /** False on a detail page: the link is the list the page belongs to. */
    exact: boolean;
};

/** Where a page sits in the navigation the user can see; the longest matching link wins. */
export function placeOf(sections: NavSection[], path: string): Place | null {
    const target = PARENTS.find(([prefix]) => isUnder(path, prefix))?.[1] ?? path;
    let best: Place | null = null;
    for (const section of sections) {
        for (const link of flattenNavItems(section.items)) {
            const longer = link.href.length > (best?.link.href.length ?? 0);
            if (longer && matches(target, link.href)) best = { section, link, exact: link.href === path };
        }
    }
    return best;
}

export type Crumb = { label: string; href?: string };

/**
 * The trail in the top bar: module, then the screen (a link back to the list on detail pages).
 * The Início module has no name of its own there: its agendas are named by their group.
 */
export function crumbsOf(place: Place | null): Crumb[] {
    if (!place) return [];
    const { section, link, exact } = place;
    const parent = section.title || link.group;
    const screen = { label: link.label, href: exact ? undefined : link.href };
    return parent && parent !== link.label ? [{ label: parent }, screen] : [screen];
}
