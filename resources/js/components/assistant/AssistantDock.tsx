import { Link } from '@inertiajs/react';
import { type KeyboardEvent, type RefObject, useEffect, useLayoutEffect, useRef } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { canAnimate, TEMPO } from '../motion';
import { land, lift } from '../motion/surface';
import { whenDone } from '../motion/tempo';
import { buttonClasses, GlassSurface } from '../ui';
import { useActions, useLink } from './context';
import type { Flights } from './flights';
import { IconButton } from './IconButton';
import { useShortcut } from './lifecycle';
import { PanelBody } from './PanelBody';
import { isFromList, PANEL_ID, pillButton } from './places';
import { Alive, useLife } from './rooms';
import { ASSISTANT_HREF } from './screen';
import { usePanelOpen } from './usePanelOpen';
import { useToggle } from './useToggle';

/**
 * Out of what was pressed, or of the pill: over the top bar while it grows, under the bar's own menus
 * once it is there. The pill is real glass and stays where it is, so the panel fades out of its look
 * and back into it.
 */
function open(panel: HTMLElement, flights: Flights) {
    flights.open(PANEL_ID, panel, pillButton());
    if (canAnimate()) panel.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 110, easing: 'ease-out' });
    panel.dataset.growing = '';
    whenDone(panel.getAnimations?.() ?? [], () => delete panel.dataset.growing);
}

function foldIntoPill(panel: HTMLElement) {
    const pill = pillButton();
    if (panel.contains(document.activeElement)) pill?.focus({ preventScroll: true });
    const lifted = lift(panel);
    if (!lifted) return;
    land(lifted, pill);
    lifted.copy.animate([{ opacity: 1 }, { opacity: 1, offset: 0.62 }, { opacity: 0 }], {
        duration: TEMPO.fold.duration,
        fill: 'forwards',
    });
}

/** The panel and the pill are one body. A panel that was open before the page loaded is just there. */
function useBody(ref: RefObject<HTMLElement | null>, restored: boolean) {
    const still = useRef(restored);
    const { flights } = useLink();
    useLayoutEffect(() => {
        const panel = ref.current;
        if (!panel) return undefined;
        if (!still.current) open(panel, flights);
        return () => foldIntoPill(panel);
    }, [ref, flights]);
}

function PanelHeader({ onFold }: { onFold: () => void }) {
    return (
        <header className="flex h-12 shrink-0 items-center gap-1 pr-2 pl-4">
            <h2 className="mr-auto text-[0.9375rem] font-semibold text-foreground">{text.name}</h2>
            <Link href={ASSISTANT_HREF} className={buttonClasses('ghost', 'sm', 'text-foreground-muted')}>
                {text.panel.history}
            </Link>
            <IconButton icon="fold" label={text.panel.fold} onClick={onFold} />
        </header>
    );
}

function AssistantPanel({ restored }: { restored: boolean }) {
    const ref = useRef<HTMLElement>(null);
    const life = useLife();
    const { closePanel } = useActions();
    useBody(ref, restored);
    const onKeyDown = (event: KeyboardEvent) => {
        if (event.key !== 'Escape' || event.defaultPrevented || isFromList(event.target)) return;
        event.stopPropagation();
        closePanel();
    };
    return (
        <GlassSurface
            as="aside"
            ref={ref}
            id={PANEL_ID}
            aria-label={text.name}
            data-assistant="panel"
            onKeyDown={onKeyDown}
            className="ax-assistant fixed top-[4.5rem] right-3 bottom-3 z-[25] w-[min(27.5rem,calc(100vw-1.5rem))] rounded-3xl print:hidden"
        >
            <div data-morph className="h-full">
                <Alive life={life}>
                    <div className="flex h-full flex-col">
                        <PanelHeader onFold={closePanel} />
                        <PanelBody />
                    </div>
                </Alive>
            </div>
        </GlassSurface>
    );
}

/**
 * Where the assistant opens (#394): a panel under the top bar, and the column the page gives it on a
 * wide window. It lives in the shell, so it stays while the pages behind it change.
 */
export function AssistantDock() {
    const { available } = useLink();
    const open = usePanelOpen();
    const first = useRef(true);
    useEffect(() => {
        first.current = false;
    }, []);
    useShortcut(useToggle(), available);
    if (!available) return null;
    return (
        <>
            <div aria-hidden="true" data-open={open || undefined} className="ax-assistant-room print:hidden" />
            {open && <AssistantPanel restored={first.current} />}
        </>
    );
}
