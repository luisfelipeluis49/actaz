import { type KeyboardEvent, useEffect, useId, useMemo, useRef, useState } from 'react';

import { cn } from './cn';
import {
    type CommandGroup,
    type CommandItem,
    filterCommandGroups,
    isCommandShortcut,
    type RemoteResults,
    resultCountLabel,
} from './command-filter';
import { ModalContent, useCloseEvents, useDialogGlassMode, useModal } from './Dialog';
import { nextRovingIndex } from './keyboard';

export type { CommandGroup, CommandItem, RemoteResults } from './command-filter';

/** What to offer besides the results, for the search as it is typed. */
type Always = (query: string) => CommandGroup;

export type CommandMenuProps = {
    groups: CommandGroup[];
    /** Lines that are always there, after the results: they are neither filtered nor counted. */
    always?: Always;
    /** Records found by the server, listed after the filtered groups. */
    remote?: RemoteResults;
    /** Told of the text in the field, also when the menu opens with an empty one. */
    onQueryChange?: (query: string) => void;
    open?: boolean;
    onOpenChange?: (open: boolean) => void;
    /** Listen for the command shortcut (⌘K on Apple platforms, Ctrl+K elsewhere; both are accepted). Default true. */
    shortcut?: boolean;
    label?: string;
    placeholder?: string;
    /** The control it opens out of, whichever way it was opened (the shortcut presses no button). */
    origin?: () => HTMLElement | null;
};

function useCommandOpen(
    open: boolean | undefined,
    onOpenChange: ((open: boolean) => void) | undefined,
    shortcut: boolean,
) {
    const [inner, setInner] = useState(false);
    const current = open ?? inner;
    const latest = useRef({ current, onOpenChange, controlled: open !== undefined });
    useEffect(() => {
        latest.current = { current, onOpenChange, controlled: open !== undefined };
    });
    const setOpen = useMemo(
        () => (next: boolean) => {
            if (!latest.current.controlled) setInner(next);
            latest.current.onOpenChange?.(next);
        },
        [],
    );
    useEffect(() => {
        if (!shortcut) return undefined;
        const onKey = (event: globalThis.KeyboardEvent) => {
            if (!isCommandShortcut(event)) return;
            event.preventDefault();
            setOpen(!latest.current.current);
        };
        document.addEventListener('keydown', onKey);
        return () => document.removeEventListener('keydown', onKey);
    }, [shortcut, setOpen]);
    return [current, setOpen] as const;
}

type ListProps = {
    groups: CommandGroup[];
    /** The group that stays in sight under the ones that scroll. */
    always: CommandGroup | null;
    listId: string;
    active: number;
    optionId: (index: number) => string;
    onPick: (item: CommandItem) => void;
    onHover: (index: number) => void;
};

type OptionProps = { item: CommandItem; id: string; selected: boolean; onPick: () => void; onHover: () => void };

function OptionWords({ item }: { item: CommandItem }) {
    if (item.icon) {
        return (
            <span className="flex min-w-0 items-center gap-2.5">
                {item.icon}
                <span className="truncate">{item.label}</span>
            </span>
        );
    }
    if (!item.detail) return <span>{item.label}</span>;
    return (
        <span className="min-w-0">
            <span className="block truncate">{item.label}</span>
            <span className="block truncate text-xs opacity-80">{item.detail}</span>
        </span>
    );
}

function CommandOption({ item, id, selected, onPick, onHover }: OptionProps) {
    return (
        <div
            id={id}
            role="option"
            aria-selected={selected}
            onClick={onPick}
            onMouseMove={onHover}
            className="flex cursor-pointer items-center justify-between gap-3 rounded-control px-3 py-2 text-sm text-foreground transition-colors duration-100 aria-selected:bg-primary aria-selected:text-primary-foreground"
        >
            <OptionWords item={item} />
            {item.hint && <span className="shrink-0 text-xs opacity-80">{item.hint}</span>}
        </div>
    );
}

type SectionProps = Omit<ListProps, 'groups' | 'always'> & { group: CommandGroup; from: number; fixed?: boolean };

/** One group of options; `from` is the place of its first one in the whole list. */
function CommandSection({ group, from, fixed = false, listId, active, optionId, onPick, onHover }: SectionProps) {
    const heading = `${listId}-${group.id}`;
    return (
        <div
            role="group"
            aria-labelledby={heading}
            className={fixed ? 'sticky -bottom-2 -mx-2 -mb-2 border-t border-border bg-surface p-2' : 'py-1'}
        >
            <div
                id={heading}
                role="presentation"
                className={cn(
                    'px-3 py-1.5 text-xs font-semibold tracking-wide text-foreground-muted uppercase',
                    fixed && 'sr-only',
                )}
            >
                {group.label}
            </div>
            {group.items.map((item, i) => (
                <CommandOption
                    key={item.id}
                    {...{ item, id: optionId(from + i), selected: from + i === active }}
                    onPick={() => onPick(item)}
                    onHover={() => onHover(from + i)}
                />
            ))}
        </div>
    );
}

function CommandList({ groups, always, ...list }: ListProps) {
    const flat = groups.flatMap((group) => group.items);
    return (
        <div
            id={list.listId}
            role="listbox"
            aria-label="Resultados"
            data-morph-scroll
            className={cn('max-h-[50vh] overflow-y-auto bg-surface p-2', always && 'scroll-pb-16')}
        >
            {groups.map((group) => (
                <CommandSection key={group.id} {...list} group={group} from={flat.indexOf(group.items[0])} />
            ))}
            {always && <CommandSection {...list} group={always} from={flat.length} fixed />}
        </div>
    );
}

function usePalette(
    groups: CommandGroup[],
    query: string,
    always: Always | undefined,
    remote: RemoteResults | undefined,
) {
    const [active, setActive] = useState(0);
    const local = useMemo(() => filterCommandGroups(groups, query), [groups, query]);
    const filtered = useMemo(() => [...local, ...(remote?.groups ?? [])], [local, remote?.groups]);
    const extra = useMemo(() => always?.(query) ?? null, [always, query]);
    const found = useMemo(() => filtered.flatMap((group) => group.items), [filtered]);
    const flat = extra ? [...found, ...extra.items] : found;
    const [lastQuery, setLastQuery] = useState(query);
    if (lastQuery !== query) {
        setLastQuery(query);
        setActive(0);
    }
    const last = Math.max(flat.length - 1, 0);
    // Until the server answers, Enter runs only the commands: not an older record, nor the line for the assistant.
    const commands = local.reduce((count, group) => count + group.items.length, 0);
    const ready = !remote?.pending || Math.min(active, last) < commands;
    return { filtered, extra, found: found.length, flat, active: Math.min(active, last), setActive, ready };
}

function useListKeys(
    flat: CommandItem[],
    active: number,
    setActive: (index: number) => void,
    pick: (item: CommandItem) => void,
    ready: boolean,
) {
    return (event: KeyboardEvent<HTMLInputElement>) => {
        const arrow = event.key === 'ArrowDown' || event.key === 'ArrowUp';
        const next = arrow ? nextRovingIndex(event.key, active, flat.length, 'vertical') : null;
        if (next !== null) setActive(next);
        if (event.key === 'Enter' && ready && flat[active]) pick(flat[active]);
        if (next !== null || event.key === 'Enter') event.preventDefault();
    };
}

type InputProps = {
    label: string;
    placeholder: string;
    listId: string;
    activeId: string | undefined;
    query: string;
    onQuery: (query: string) => void;
    onKeyDown: (event: KeyboardEvent<HTMLInputElement>) => void;
};

function CommandInput({ label, placeholder, listId, activeId, query, onQuery, onKeyDown }: InputProps) {
    return (
        <input
            type="text"
            role="combobox"
            aria-label={label}
            aria-expanded="true"
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={activeId}
            value={query}
            onChange={(event) => onQuery(event.target.value)}
            onKeyDown={onKeyDown}
            placeholder={placeholder}
            autoComplete="off"
            spellCheck={false}
            className="w-full border-b border-border bg-transparent px-5 py-4 text-base text-foreground outline-none placeholder:text-foreground-muted"
        />
    );
}

/** What the list cannot say for itself: nothing found, still searching, or why the search failed. */
function Missing({ query, found, remote }: { query: string; found: number; remote?: RemoteResults }) {
    const empty = remote?.pending ? 'Buscando…' : `Nenhum resultado para “${query}”.`;
    const words = remote?.problem ?? (found === 0 ? empty : null);
    return words && <p className="bg-surface px-5 pt-4 pb-2 text-sm text-foreground-muted">{words}</p>;
}

type PaletteProps = Pick<CommandMenuProps, 'groups' | 'always' | 'remote' | 'onQueryChange'> & {
    label: string;
    placeholder: string;
    onClose: () => void;
};

/** The open palette. Mounted only while open, so the query starts empty every time. */
function CommandPalette({ groups, always, remote, onQueryChange, label, placeholder, onClose }: PaletteProps) {
    const [query, setQuery] = useState('');
    const { filtered, extra, found, flat, active, setActive, ready } = usePalette(groups, query, always, remote);
    useEffect(() => onQueryChange?.(query), [onQueryChange, query]);
    const id = useId();
    const optionId = (index: number) => `${id}-option-${index}`;
    const pick = (item: CommandItem) => {
        onClose();
        item.onSelect(document.getElementById(optionId(flat.indexOf(item))) ?? undefined);
    };
    const onKeyDown = useListKeys(flat, active, setActive, pick, ready);
    const activeId = flat.length > 0 ? optionId(active) : undefined;
    useEffect(() => {
        if (activeId) document.getElementById(activeId)?.scrollIntoView?.({ block: 'nearest' });
    }, [activeId]);
    return (
        <>
            <CommandInput
                {...{ label, placeholder, query, onKeyDown, activeId }}
                listId={`${id}-list`}
                onQuery={setQuery}
            />
            <Missing {...{ query, found, remote }} />
            <CommandList
                {...{ optionId, active }}
                groups={filtered}
                always={extra}
                listId={`${id}-list`}
                onPick={pick}
                onHover={setActive}
            />
            <p role="status" className="sr-only">
                {remote?.pending ? 'Buscando…' : resultCountLabel(found)}
            </p>
        </>
    );
}

/**
 * Command palette (⌘K on Apple platforms, Ctrl+K elsewhere): a modal (native <dialog>) with glass chrome and a solid result
 * list. Combobox pattern: focus stays in the search field, ArrowUp/ArrowDown move the active
 * option (`aria-activedescendant`), Enter runs it, Escape closes. Accent-insensitive search.
 */
export function CommandMenu(props: CommandMenuProps) {
    const { groups, always, remote, onQueryChange, open, onOpenChange, shortcut = true, origin, ...text } = props;
    const { label = 'Paleta de comandos', placeholder = 'Buscar ações, processos e clientes…' } = text;
    const [isOpen, setOpen] = useCommandOpen(open, onOpenChange, shortcut);
    const ref = useRef<HTMLDialogElement>(null);
    const close = () => setOpen(false);
    useModal(ref, isOpen, origin);
    useCloseEvents(ref, close, isOpen);
    return (
        <dialog
            ref={ref}
            aria-label={label}
            data-glass="frosted"
            data-glass-mode={useDialogGlassMode()}
            onClick={(event) => event.target === event.currentTarget && close()}
            className="ax-glass mx-auto mt-[12vh] w-[calc(100%-2rem)] max-w-xl overflow-hidden rounded-panel p-0 backdrop:bg-black/40"
        >
            {isOpen && (
                <ModalContent>
                    <CommandPalette
                        {...{ groups, always, remote, onQueryChange, label, placeholder }}
                        onClose={close}
                    />
                </ModalContent>
            )}
        </dialog>
    );
}
