import { Link } from '@inertiajs/react';
import { type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useId, useRef, useState } from 'react';

import { hasAssistant, useOpenAssistant } from '../../components/assistant';
import { ActazMark } from '../../components/brand/ActazMark';
import { Pop, Swap, Thumb, type ThumbTrail } from '../../components/motion';
import { cn } from '../../components/ui';
import { AccountMenu, type ShellUser } from './AccountMenu';
import type { NavSection } from './nav';
import { NavIcon } from './NavIcons';
import { currentPathOf, type NavCounts, NavList } from './NavList';
import { placeOf } from './place';

export type { ShellUser };

type SidebarProps = {
    firmName: string;
    sections: NavSection[];
    currentUrl: string;
    user: ShellUser;
    counts?: NavCounts;
};

const COLLAPSED_KEY = 'actaz:sidebar-collapsed';
const ASSISTANT_HREF = '/erp/juridico/agentes';

/** The module shown in the panel: follows the current page, a rail click previews another one. */
function useActiveModule(sections: NavSection[], currentUrl: string) {
    const current = placeOf(sections, currentPathOf(currentUrl))?.section.id ?? sections[0]?.id ?? '';
    const [state, setState] = useState({ url: currentUrl, id: current });
    const id = state.url === currentUrl ? state.id : current;
    return [id, current, (next: string) => setState({ url: currentUrl, id: next })] as const;
}

/** Rail-only mode on desktop, remembered per browser. */
function useCollapsed() {
    const [collapsed, setCollapsed] = useState(() => {
        try {
            return window.localStorage.getItem(COLLAPSED_KEY) === '1';
        } catch {
            return false;
        }
    });
    useEffect(() => {
        try {
            window.localStorage.setItem(COLLAPSED_KEY, collapsed ? '1' : '0');
        } catch {
            /* storage unavailable: the choice lasts for this visit only */
        }
    }, [collapsed]);
    return [collapsed, setCollapsed] as const;
}

/** Up/Down (and Home/End) move between the rail's module tabs, as in a vertical tablist. */
function onRailKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const tabs = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    const index = tabs.indexOf(document.activeElement as HTMLButtonElement);
    const moves: Record<string, number> = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: tabs.length - 1 };
    if (!(event.key in moves) || index < 0) return;
    event.preventDefault();
    tabs[(moves[event.key] + tabs.length) % tabs.length]?.focus();
}

type TabProps = {
    section: NavSection;
    prefix: string;
    selected: boolean;
    holdsPage: boolean;
    trail: ThumbTrail;
    onSelect: () => void;
};

function RailTab({ section, prefix, selected, holdsPage, trail, onSelect }: TabProps) {
    return (
        <button
            type="button"
            role="tab"
            id={`${prefix}-tab-${section.id}`}
            aria-selected={selected}
            aria-controls={`${prefix}-panel-${section.id}`}
            aria-label={section.label}
            title={section.label}
            tabIndex={selected ? 0 : -1}
            onClick={onSelect}
            className={cn(
                'ax-focus-ring relative grid size-10 place-items-center rounded-xl transition-colors',
                selected
                    ? 'text-highlight'
                    : 'text-rail-foreground/70 hover:bg-rail-foreground/10 hover:text-rail-foreground',
            )}
        >
            {selected && <Thumb trail={trail} className="absolute inset-0 rounded-xl bg-rail-foreground/14" />}
            <NavIcon name={section.icon} className="relative size-5" />
            {holdsPage && !selected && (
                <Pop className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-highlight">{null}</Pop>
            )}
        </button>
    );
}

type RailProps = {
    sections: NavSection[];
    prefix: string;
    active: string;
    current: string;
    onSelect: (id: string) => void;
    footer: ReactNode;
    rounded: string;
};

/** Dark module rail: brand mark, one tab per module, then the footer controls and the account. */
function Rail({ sections, prefix, active, current, onSelect, footer, rounded }: RailProps) {
    const trail: ThumbTrail = useRef(null);
    return (
        <div
            className={cn(
                'flex w-16 shrink-0 flex-col items-center bg-rail py-4 text-rail-foreground transition-[border-radius] duration-300',
                rounded,
            )}
        >
            <Link href="/erp" prefetch="hover" aria-label="ActaZ, início" className="ax-focus-ring rounded-lg">
                <ActazMark variant="core" tone="white" width={34} />
            </Link>
            <div
                role="tablist"
                aria-label="Módulos"
                aria-orientation="vertical"
                onKeyDown={onRailKeyDown}
                className="mt-6 flex flex-col gap-1.5"
            >
                {sections.map((section) => (
                    <RailTab
                        key={section.id}
                        {...{ section, prefix, trail }}
                        selected={section.id === active}
                        holdsPage={section.id === current}
                        onSelect={() => onSelect(section.id)}
                    />
                ))}
            </div>
            <div className="mt-auto flex flex-col items-center gap-2">{footer}</div>
        </div>
    );
}

/** A plain click; with a modifier or another button the browser opens the link where it was asked to. */
const isPlainClick = (event: MouseEvent) =>
    event.button === 0 && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey;

/** Bottom card, for users with the assistant: opens it over the page, and is still a link to its own. */
function AssistantCard({ onOpen }: { onOpen?: () => void }) {
    const openAssistant = useOpenAssistant();
    const open = (event: MouseEvent) => {
        if (!isPlainClick(event)) return;
        event.preventDefault();
        openAssistant(event.currentTarget as HTMLElement);
        onOpen?.();
    };
    return (
        <Link
            href={ASSISTANT_HREF}
            onClick={open}
            className="ax-focus-ring mx-3 mb-3 flex items-center gap-3 rounded-2xl border border-border bg-background/70 p-3 transition-colors hover:border-border-strong"
        >
            <span className="grid size-9 shrink-0 place-items-center rounded-xl bg-highlight text-highlight-foreground">
                <NavIcon name="sparkles" className="size-[18px]" />
            </span>
            <span className="min-w-0">
                <span className="block text-sm font-medium text-foreground">Assistente jurídico</span>
                <span className="block truncate text-xs text-foreground-muted">Prazos, peças e jurisprudência</span>
            </span>
        </Link>
    );
}

type PanelProps = SidebarProps & {
    prefix: string;
    active: string;
    header?: ReactNode;
    onNavigate?: () => void;
    rounded: string;
};

/** The active module's links under its name, the assistant card and the firm the user works in. */
function Panel({
    sections,
    currentUrl,
    counts = {},
    firmName,
    prefix,
    active,
    header,
    onNavigate,
    rounded,
}: PanelProps) {
    const section = sections.find((s) => s.id === active);
    return (
        <div className={cn('flex w-[248px] min-w-0 flex-col bg-surface', rounded)}>
            <div className="flex items-center justify-between gap-2 px-5 pt-5 pb-3">
                <h2 className="truncate font-serif text-xl text-foreground">
                    <Swap value={section?.id}>{section?.label}</Swap>
                </h2>
                {header}
            </div>
            <NavList
                {...{ sections, currentUrl, counts, onNavigate }}
                activeModule={active}
                idPrefix={prefix}
                className="min-h-0 flex-1 overflow-y-auto [scrollbar-width:thin] [scrollbar-color:var(--ax-border-strong)_transparent]"
            />
            {hasAssistant(sections) && <AssistantCard onOpen={onNavigate} />}
            <p className="flex items-center gap-2 border-t border-border px-5 py-3 text-xs text-foreground-muted">
                <NavIcon name="building" className="size-4 shrink-0" />
                <span className="truncate">{firmName}</span>
            </p>
        </div>
    );
}

function IconButton({
    label,
    icon,
    onClick,
    className,
}: {
    label: string;
    icon: 'panel';
    onClick: () => void;
    className?: string;
}) {
    return (
        <button
            type="button"
            aria-label={label}
            title={label}
            onClick={onClick}
            className={cn('ax-focus-ring grid size-9 place-items-center rounded-[10px] transition-colors', className)}
        >
            <NavIcon name={icon} className="size-[18px]" />
        </button>
    );
}

/** Rail and module panel, shared by the desktop sidebar and the mobile drawer. */
export function SidebarContent(props: SidebarProps & { onNavigate?: () => void; header?: ReactNode }) {
    const prefix = `nav${useId().replace(/:/g, '')}`;
    const [active, current, setActive] = useActiveModule(props.sections, props.currentUrl);
    return (
        <div className="flex h-full min-h-0">
            <Rail
                {...{ prefix, active, current }}
                sections={props.sections}
                onSelect={setActive}
                rounded=""
                footer={<AccountMenu user={props.user} />}
            />
            <Panel {...props} prefix={prefix} active={active} rounded="" />
        </div>
    );
}

function CollapseToggle({ collapsed, onToggle }: { collapsed: boolean; onToggle: () => void }) {
    return (
        <IconButton
            label={collapsed ? 'Mostrar painel' : 'Recolher painel'}
            icon="panel"
            onClick={onToggle}
            className="text-rail-foreground/70 hover:bg-rail-foreground/10 hover:text-rail-foreground"
        />
    );
}

/**
 * Persistent floating sidebar from `lg` up (#379): a dark module rail plus a plain panel with
 * the active module's links; the panel folds away to leave the rail. Below `lg` the drawer
 * shows the same content.
 */
export function DesktopSidebar(props: SidebarProps) {
    const prefix = `nav${useId().replace(/:/g, '')}`;
    const [active, current, setActive] = useActiveModule(props.sections, props.currentUrl);
    const [collapsed, setCollapsed] = useCollapsed();
    const select = (id: string) => {
        setActive(id);
        setCollapsed(false);
    };
    const toggle = <CollapseToggle collapsed={collapsed} onToggle={() => setCollapsed(!collapsed)} />;
    return (
        <aside
            aria-label="Barra lateral"
            data-shell="sidebar"
            data-collapsed={collapsed || undefined}
            className="sticky top-0 hidden h-dvh shrink-0 p-3 pr-0 lg:block print:hidden"
        >
            <div className="flex h-full rounded-[22px] border border-border shadow-elev-2">
                <Rail
                    {...{ prefix, active, current }}
                    sections={props.sections}
                    onSelect={select}
                    rounded={collapsed ? 'rounded-[21px]' : 'rounded-l-[21px]'}
                    footer={
                        <>
                            {toggle}
                            <AccountMenu user={props.user} />
                        </>
                    }
                />
                <div inert={collapsed} className="ax-side-panel h-full overflow-hidden rounded-r-[21px]">
                    <Panel {...props} prefix={prefix} active={active} rounded="h-full" />
                </div>
            </div>
        </aside>
    );
}
