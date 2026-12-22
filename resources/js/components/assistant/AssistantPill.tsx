import { type KeyboardEvent, useMemo } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { NavIcon } from '../../layouts/erp/NavIcons';
import { GlassButton } from '../liquid-glass';
import { Swap } from '../motion';
import { useAssistantState, useLink, useOnOwnPage } from './context';
import { PANEL_ID } from './places';
import { shareOf, StateMark } from './StateMark';
import { usePanelOpen } from './usePanelOpen';
import { useToggle } from './useToggle';
import { type PillState, pillState } from './wording';

/** The lime dot. On a phone, where there are no words, it sits on the icon. */
function WaitingDot() {
    return (
        <span className="relative grid size-[18px] place-items-center">
            <NavIcon name="sparkles" className="sm:hidden" />
            <span className="ax-waiting-dot size-2.5 rounded-full max-sm:absolute max-sm:-top-1 max-sm:-right-1" />
        </span>
    );
}

/** The ring of the running task closes into the check of the finished one, so both are one drawing. */
function PillMark({ state }: { state: PillState }) {
    if (state.kind === 'idle') return <NavIcon name="sparkles" />;
    if (state.kind === 'waiting') return <WaitingDot />;
    const mark = { working: 'working', ready: 'done', failed: 'failed' } as const;
    const filled = state.kind === 'working' ? shareOf(state.progress) : 1;
    return <StateMark mark={mark[state.kind]} filled={filled} className="!size-[18px]" />;
}

const DRAWN: Record<PillState['kind'], string> = {
    idle: 'spark',
    waiting: 'dot',
    working: 'ring',
    ready: 'ring',
    failed: 'ring',
};

/**
 * What the pill shows. It takes no props and reads the store itself: the glass button draws a label
 * whose props changed all over again, and here only the words may change.
 */
function PillFace() {
    const runs = useAssistantState((state) => state.runs);
    const unread = useAssistantState((state) => state.unread);
    const off = useAssistantState((state) => state.aiEnabled === false);
    const state = useMemo(() => pillState(off ? [] : runs, off ? null : unread), [off, runs, unread]);
    const words = state.kind === 'idle' ? text.name : state.words;
    return (
        <span className="inline-flex items-center gap-2" data-pill={state.kind}>
            <Swap value={DRAWN[state.kind]}>
                <PillMark state={state} />
            </Swap>
            <span className="max-sm:sr-only">
                {state.kind !== 'idle' && <span className="sr-only">{text.name}: </span>}
                <Swap value={words} className="ax-words">
                    {words}
                </Swap>
            </span>
        </span>
    );
}

/** The assistant in the top bar: it says what it is doing, and opens. */
export function AssistantPill() {
    const { available } = useLink();
    const open = usePanelOpen();
    const onOwnPage = useOnOwnPage();
    const toggle = useToggle();
    /* Without a composer in the panel the focus stays here, and Escape must fold it all the same. */
    const fold = (event: KeyboardEvent) => {
        if (event.key === 'Escape' && open) toggle();
    };
    if (!available) return null;
    return (
        <GlassButton
            onClick={toggle}
            onKeyDown={fold}
            data-assistant="pill"
            aria-expanded={onOwnPage ? undefined : open}
            aria-controls={open ? PANEL_ID : undefined}
            aria-keyshortcuts="Control+J Meta+J"
            title={text.composer.shortcut}
            className="!px-4 !font-medium max-sm:w-10 max-sm:!px-0"
        >
            <PillFace />
        </GlassButton>
    );
}
