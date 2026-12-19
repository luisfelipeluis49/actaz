import type { CommandGroup } from '../../components/ui';
import type { ResolvedTheme, ThemePreference } from '../../lib/theme';
import type { NavSection } from './nav';

export type CommandActions = {
    navigate: (href: string) => void;
    setTheme: (preference: ThemePreference) => void;
    resolvedTheme: ResolvedTheme;
};

/** Quick actions first: back to the dashboard, the notification inbox and the theme switches. */
function quickActions({ navigate, setTheme, resolvedTheme }: CommandActions): CommandGroup {
    const other: ThemePreference = resolvedTheme === 'dark' ? 'light' : 'dark';
    return {
        id: 'acoes-rapidas',
        label: 'Ações rápidas',
        items: [
            {
                id: 'painel',
                label: 'Ir para o painel',
                keywords: ['início', 'dashboard'],
                onSelect: () => navigate('/erp'),
            },
            {
                id: 'notificacoes',
                label: 'Notificações',
                hint: 'Caixa de entrada',
                keywords: ['avisos', 'alertas', 'caixa de entrada', 'preferências', 'e-mail'],
                onSelect: () => navigate('/erp/notificacoes'),
            },
            {
                id: 'alternar-tema',
                label: 'Alternar tema',
                hint: other === 'dark' ? 'Escuro' : 'Claro',
                keywords: ['modo escuro', 'modo claro', 'aparência'],
                onSelect: () => setTheme(other),
            },
            {
                id: 'tema-sistema',
                label: 'Usar tema do sistema',
                keywords: ['aparência', 'automático'],
                onSelect: () => setTheme('system'),
            },
        ],
    };
}

/**
 * Command-menu groups built only from the already permission-filtered sections, so the menu can
 * never offer a route the sidebar hides. The href is the item id: labels repeat across areas.
 */
export function buildCommandGroups(sections: NavSection[], actions: CommandActions): CommandGroup[] {
    const navigation = sections.map((section, index) => ({
        id: `secao-${index}`,
        label: section.title,
        items: section.items.map((item) => ({
            id: item.href,
            label: item.label,
            hint: section.title,
            keywords: [section.title, item.href],
            onSelect: () => actions.navigate(item.href),
        })),
    }));
    return [quickActions(actions), ...navigation];
}
