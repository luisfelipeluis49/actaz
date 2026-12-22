import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { draftText as text } from '../../../i18n/proposals';
import { Reveal, Swap } from '../../motion';
import { Button, Notice } from '../../ui';
import { DraftReview, type Review } from './DraftReview';
import { withoutBlanks } from './payload';
import { TermsFields } from './TermsFields';
import { type Opportunity, type PricingOptions, proposalPath, type Terms, type Version } from './types';

type EditorProps = {
    opportunity: Opportunity;
    proposal: Version;
    terms: Terms;
    review: Review;
    digest: string;
    options: PricingOptions;
};

/** Follows the form to the end of the page, and says whether what is on the screen is safe. */
function SaveBar({ unsaved, saving }: { unsaved: boolean; saving: boolean }) {
    return (
        <div
            data-surface="solid"
            className="sticky bottom-4 z-10 flex items-center justify-between gap-4 rounded-card border border-border bg-surface-elevated px-5 py-3 shadow-elev-2"
        >
            <p role="status" className="text-sm whitespace-nowrap text-foreground-muted">
                <Swap value={unsaved}>{unsaved ? text.unsaved : text.saved}</Swap>
            </p>
            <Button type="submit" variant={unsaved ? 'primary' : 'secondary'} loading={saving}>
                {text.save}
            </Button>
        </div>
    );
}

/** What the server kept becomes what there is to compare with, and what is on screen if nobody typed since. */
function useDraft(href: string, terms: Terms) {
    const form = useForm({ terms });
    function save(event: FormEvent) {
        event.preventDefault();
        const sent = form.data.terms;
        form.transform((data) => ({ terms: withoutBlanks(data.terms) }));
        form.patch(href, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: ({ props }) => {
                const { terms: kept } = props as unknown as EditorProps;
                form.setDefaults({ terms: kept });
                form.setData((now) => (now.terms === sent ? { terms: kept } : now));
            },
        });
    }
    return { form, save };
}

/** The terms on the left, saved as often as one likes; on the right, what the rules say of them. */
export function DraftEditor({ opportunity, proposal, terms, review, digest, options }: EditorProps) {
    const href = `${proposalPath(opportunity.id)}/${proposal.id}`;
    const { form, save } = useDraft(href, terms);
    const problems = Object.values(form.errors as Record<string, string>);
    return (
        <div className="grid items-start gap-6 xl:grid-cols-[minmax(0,1.75fr)_minmax(20rem,1fr)]">
            <form onSubmit={save} className="min-w-0 space-y-4">
                <TermsFields
                    terms={form.data.terms}
                    area={opportunity.practice_area}
                    options={options}
                    onChange={(next) => form.setData('terms', next)}
                />
                {problems.length > 0 && (
                    <Reveal>
                        <Notice tone="danger" role="alert">
                            {problems.join(' ')}
                        </Notice>
                    </Reveal>
                )}
                <SaveBar unsaved={form.isDirty} saving={form.processing} />
            </form>
            <DraftReview
                opportunityId={opportunity.id}
                href={href}
                digest={digest}
                review={review}
                terms={terms}
                unsaved={form.isDirty ? form.data.terms : null}
                saving={form.processing}
            />
        </div>
    );
}
