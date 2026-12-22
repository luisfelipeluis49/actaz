import { Link } from '@inertiajs/react';
import {
    cloneElement,
    type KeyboardEvent,
    type ReactElement,
    type ReactNode,
    type RefObject,
    useEffect,
    useId,
    useLayoutEffect,
    useRef,
    useState,
} from 'react';

import { fold, grow } from '../motion/surface';
import { px } from '../motion/tempo';
import { cn } from './cn';
import { GlassSurface } from './GlassSurface';
import { MoreIcon } from './icons';
import { nextRovingIndex } from './keyboard';

export type MenuItem = {
    label: string;
    /** A 16 px line icon. Give one to every item of a menu, or to none. */
    icon?: ReactNode;
    /** Where the item leads. Without it, `onSelect` says what the item does. */
    href?: string;
    /** The address is a file: the browser downloads it instead of visiting. */
    download?: boolean;
    onSelect?: () => void;
    tone?: 'danger';
    disabled?: boolean;
    /** Starts a new group, with a line above. */
    separated?: boolean;
};

export type MenuProps = {
    /** Says what the actions are for: "Ações do título 128". */
    label: string;
    /** Conditional items may be `false`. Without any item nothing is drawn. */
    items: (MenuItem | false | null | undefined)[];
    /** A button of your own, such as "Mais"; the default is a round "…" button. */
    trigger?: ReactElement<TriggerProps>;
    align?: 'start' | 'end';
};

type TriggerProps = {
    id?: string;
    onClick?: () => void;
    'aria-expanded'?: boolean;
    'aria-haspopup'?: 'menu';
    'aria-controls'?: string;
};

const GAP = 6;
const EDGE = 12;

/** Under the button when it fits, above it otherwise, and always inside the window. */
function place(panel: HTMLElement, button: HTMLElement, align: MenuProps['align']) {
    const box = button.getBoundingClientRect();
    const { offsetWidth: width, offsetHeight: height } = panel;
    const left = align === 'start' ? box.left : box.right - width;
    const below = box.bottom + GAP;
    const fits = below + height <= window.innerHeight - EDGE;
    panel.style.left = px(Math.max(EDGE, Math.min(left, window.innerWidth - width - EDGE)));
    panel.style.top = px(fits ? below : Math.max(EDGE, box.top - GAP - height));
}

function Item({ item, onDone }: { item: MenuItem; onDone: () => void }) {
    const look = cn(
        'flex w-full cursor-pointer items-center gap-2.5 rounded-control px-3 py-2 text-left text-sm outline-none transition-colors',
        'hover:bg-foreground/7 focus-visible:bg-foreground/7 disabled:cursor-not-allowed disabled:opacity-55',
        item.tone === 'danger' ? 'text-danger-emphasis' : 'text-foreground',
    );
    const content = (
        <>
            {item.icon && <span className="shrink-0 text-foreground-muted">{item.icon}</span>}
            {item.label}
        </>
    );
    const shared = { role: 'menuitem', tabIndex: -1, className: look } as const;
    if (item.href && item.download) {
        return (
            <a {...shared} href={item.href} download onClick={onDone}>
                {content}
            </a>
        );
    }
    if (item.href) {
        return (
            <Link {...shared} href={item.href} onClick={onDone}>
                {content}
            </Link>
        );
    }
    const select = () => {
        onDone();
        item.onSelect?.();
    };
    return (
        <button {...shared} type="button" disabled={item.disabled} onClick={select}>
            {content}
        </button>
    );
}

/** Arrow keys, Home and End walk the items; a letter jumps to the next item that starts with it. */
function walk(event: KeyboardEvent<HTMLElement>) {
    const items = [...event.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)')];
    const current = items.indexOf(document.activeElement as HTMLElement);
    const letter = event.key.length === 1 && event.key !== ' ' ? event.key.toLocaleLowerCase('pt-BR') : null;
    const startsWith = (item: HTMLElement) => item.textContent?.trim().toLocaleLowerCase('pt-BR').startsWith(letter!);
    const next = letter
        ? [...items.slice(current + 1), ...items.slice(0, current + 1)].find(startsWith)
        : items[nextRovingIndex(event.key, current, items.length, 'vertical') ?? -1];
    if (!next) return;
    event.preventDefault();
    next.focus();
}

/** Closes when the person goes elsewhere: presses outside, scrolls what is behind, resizes the window. */
function useCloseElsewhere(panel: RefObject<HTMLElement | null>, button: HTMLElement | null, close: () => void) {
    const latest = useRef(close);
    useEffect(() => {
        latest.current = close;
    });
    useEffect(() => {
        const onPointerDown = ({ target }: Event) => {
            if (!panel.current?.contains(target as Node) && !button?.contains(target as Node)) latest.current();
        };
        const onScroll = ({ target }: Event) => {
            if (!panel.current?.contains(target as Node)) latest.current();
        };
        const onResize = () => latest.current();
        document.addEventListener('pointerdown', onPointerDown);
        document.addEventListener('scroll', onScroll, { capture: true, passive: true });
        window.addEventListener('resize', onResize);
        return () => {
            document.removeEventListener('pointerdown', onPointerDown);
            document.removeEventListener('scroll', onScroll, { capture: true });
            window.removeEventListener('resize', onResize);
        };
    }, [panel, button]);
}

type PanelProps = { id: string; buttonId: string; label: string; items: MenuItem[]; align: MenuProps['align'] };

function MenuPanel({ id, buttonId, label, items, align, onClose }: PanelProps & { onClose: () => void }) {
    const ref = useRef<HTMLElement>(null);
    const button = document.getElementById(buttonId);
    useCloseElsewhere(ref, button, onClose);
    useLayoutEffect(() => {
        const panel = ref.current;
        if (!panel || !button) return undefined;
        panel.showPopover?.();
        place(panel, button, align);
        grow(panel, { from: button, keep: true });
        panel.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus({ preventScroll: true });
        return () => fold(panel);
    }, [button, align]);
    return (
        <GlassSurface
            ref={ref}
            id={id}
            role="menu"
            aria-label={label}
            popover="manual"
            data-home={buttonId}
            onKeyDown={walk}
            className="fixed inset-auto m-0 min-w-48 rounded-card p-1.5 text-left font-normal whitespace-nowrap text-foreground"
        >
            <div data-morph>
                {items.map((item) => (
                    <div key={item.label} role="none">
                        {item.separated && <hr className="mx-3 my-1.5 border-border" />}
                        <Item item={item} onDone={onClose} />
                    </div>
                ))}
            </div>
        </GlassSurface>
    );
}

function MoreButton(props: TriggerProps & { label: string }) {
    const { label, ...rest } = props;
    return (
        <button
            {...rest}
            type="button"
            aria-label={label}
            className="ax-focus-ring inline-flex size-8 cursor-pointer items-center justify-center rounded-pill text-foreground-muted transition-colors hover:bg-foreground/7 hover:text-foreground aria-expanded:bg-foreground/7 aria-expanded:text-foreground"
        >
            <MoreIcon />
        </button>
    );
}

/**
 * The actions of one thing, behind a "…" button: at the end of a table row, or a "Mais" beside the
 * main action. It opens over everything, so a table that scrolls never cuts it. A dialog opened from
 * an item grows out of that item and folds back into the "…" button.
 */
export function Menu({ label, items, trigger, align = 'end' }: MenuProps) {
    const [open, setOpen] = useState(false);
    const ownId = useId();
    const buttonId = trigger?.props.id ?? `menu-button-${ownId}`;
    const panelId = `menu-${ownId}`;
    const shown = items.filter((item) => Boolean(item)) as MenuItem[];
    if (shown.length === 0) return null;
    const close = () => {
        const inside = document.getElementById(panelId)?.contains(document.activeElement);
        if (inside) document.getElementById(buttonId)?.focus();
        setOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
        if (!open || (event.key !== 'Escape' && event.key !== 'Tab')) return;
        if (event.key === 'Escape') {
            event.stopPropagation();
            event.preventDefault(); // or the dialog around it would close too
        }
        close();
    };
    const wiring: TriggerProps = {
        id: buttonId,
        'aria-haspopup': 'menu',
        'aria-expanded': open,
        'aria-controls': open ? panelId : undefined,
        onClick: () => (open ? close() : setOpen(true)),
    };
    return (
        <span className="inline-flex" onKeyDown={onKeyDown}>
            {trigger ? cloneElement(trigger, wiring) : <MoreButton {...wiring} label={label} />}
            {open && (
                <MenuPanel id={panelId} buttonId={buttonId} label={label} items={shown} align={align} onClose={close} />
            )}
        </span>
    );
}
