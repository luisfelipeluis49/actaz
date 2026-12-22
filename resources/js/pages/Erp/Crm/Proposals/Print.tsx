import { Head, Link } from '@inertiajs/react';

import type { DocumentProps } from '../../../../components/crm/proposals/document-rows';
import { ProposalDocument } from '../../../../components/crm/proposals/ProposalDocument';
import { proposalPath } from '../../../../components/crm/proposals/types';
import { buttonClasses } from '../../../../components/ui';
import { proposalText as text } from '../../../../i18n/proposals';

/** Print view: semantic tokens on screen, a plain black-on-white page on paper in either theme. */
export default function Print(props: DocumentProps & { opportunity_id: number }) {
    return (
        <main className="mx-auto max-w-4xl space-y-6 bg-surface p-4 text-foreground sm:p-8 print:m-0 print:max-w-none print:bg-white print:p-0 print:text-black">
            <Head title={text.printView} />
            <header className="flex flex-wrap items-center justify-between gap-3 print:hidden">
                <h1 className="font-serif text-2xl leading-tight">{text.printView}</h1>
                <Link
                    className="ax-focus-ring rounded-sm font-medium text-foreground underline underline-offset-2"
                    href={`${proposalPath(props.opportunity_id)}/${props.proposal.id}`}
                >
                    {text.proposal}
                </Link>
                <button type="button" className={buttonClasses('secondary')} onClick={() => window.print()}>
                    {text.print}
                </button>
            </header>
            <ProposalDocument {...props} />
        </main>
    );
}
