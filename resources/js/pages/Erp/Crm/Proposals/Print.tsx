import { Head, Link } from '@inertiajs/react';
import { ProposalDocument, type DocumentProps } from '../../../../components/crm/ProposalDocument';
import { buttonClass, linkClass, proposalPath } from '../../../../components/crm/ProposalFields';
import { proposalText as text } from '../../../../i18n/proposals';

export default function Print(props: DocumentProps & { opportunity_id: number }) {
    return (
        <main className="mx-auto max-w-4xl space-y-6 bg-white p-4 text-slate-950 sm:p-8 print:m-0 print:max-w-none print:p-0">
            <Head title={text.printView} />
            <header className="flex flex-wrap items-center justify-between gap-3 print:hidden">
                <h1 className="text-xl font-semibold">{text.printView}</h1>
                <Link className={linkClass} href={`${proposalPath(props.opportunity_id)}/${props.proposal.id}`}>
                    {text.proposal}
                </Link>
                <button type="button" className={buttonClass} onClick={() => window.print()}>
                    {text.print}
                </button>
            </header>
            <ProposalDocument {...props} />
        </main>
    );
}
