import { useRef, useState } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { useCalled } from './AskComposer';
import { Composer } from './Composer';
import { ContextChip } from './ComposerField';
import { useActions } from './context';
import { type ComposerDraft, EMPTY_DRAFT } from './state';
import type { AskContext } from './types';

type FollowUpProps = { session: number; about: AskContext; sealed: boolean };

function placeholderOf({ case: legalCase, contact }: AskContext): string {
    if (legalCase) return text.session.askCase;
    return contact ? text.session.askContact : text.session.askMore;
}

/** The composer of a conversation: a new task about the same case or contact, with no memory of earlier answers. */
export function FollowUp({ session, about, sealed }: FollowUpProps) {
    const actions = useActions();
    const field = useRef<HTMLTextAreaElement>(null);
    const [draft, setDraft] = useState<ComposerDraft>(EMPTY_DRAFT);
    useCalled(field);
    const { case: legalCase, contact } = about;
    const subject = legalCase ?? contact;
    const send = async (prompt: string, origin: HTMLElement) => {
        const files = sealed ? [] : draft.files;
        const outcome = await actions.followUp(session, prompt, { routingMode: draft.mode, files, origin });
        if (outcome.ok) setDraft({ ...EMPTY_DRAFT, mode: draft.mode });
        return outcome;
    };
    return (
        <Composer
            main
            size="page"
            field={field}
            draft={draft}
            onChange={(change) => setDraft((before) => ({ ...before, ...change }))}
            onSend={send}
            sealed={sealed}
            label={placeholderOf(about)}
            placeholder={placeholderOf(about)}
            context={
                subject && (
                    <div className="px-1.5 pt-1">
                        <ContextChip kind={legalCase ? 'case' : 'contact'} label={subject.label} sealed={sealed} />
                    </div>
                )
            }
        />
    );
}
