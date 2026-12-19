import { Form, Link } from '@inertiajs/react';
import { ProposalDocument, type DocumentProps } from '../../../../components/crm/ProposalDocument';
import {
    Errors,
    FeeResult,
    buttonClass,
    linkClass,
    panelClass,
    primaryClass,
    proposalPath,
    type Assessment,
    type Opportunity,
} from '../../../../components/crm/ProposalFields';
import { proposalText as text } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

type Audit = { review: { assessment: Assessment }; confirmation: { codes: string[] } };

interface Props extends DocumentProps {
    firm: { name: string };
    opportunity: Opportunity;
    audit: Audit | null;
    can_manage: boolean;
    can_revise: boolean;
}

type Action = { path: string; label: string; primary?: boolean };

function availableActions(props: Props): Action[] {
    const decide =
        props.can_manage && props.proposal.status === 'sent'
            ? [
                  { path: 'aceitar', label: text.accept, primary: true },
                  { path: 'recusar', label: text.reject },
              ]
            : [];
    return [...decide, ...(props.can_revise ? [{ path: 'revisar', label: text.revise }] : [])];
}

function ActionForms({ href, actions }: { href: string; actions: Action[] }) {
    return (
        <div className="flex flex-wrap items-start gap-3">
            {actions.map((action) => (
                <Form
                    key={action.path}
                    action={`${href}/${action.path}`}
                    method="post"
                    aria-label={action.label}
                    errorBag={action.path}
                >
                    {({ errors, processing }) => (
                        <>
                            <button
                                className={action.primary ? primaryClass : buttonClass}
                                type="submit"
                                disabled={processing}
                            >
                                {action.label}
                            </button>
                            <Errors errors={errors} />
                        </>
                    )}
                </Form>
            ))}
        </div>
    );
}

function AuditPanel({ audit }: { audit: Audit }) {
    return (
        <section className={panelClass}>
            <h2 className="font-serif text-xl leading-tight text-foreground">{text.audit}</h2>
            <FeeResult assessment={audit.review.assessment}>
                {(finding) =>
                    audit.confirmation.codes.includes(finding.code) ? (
                        <p className="text-sm">✓ {text.confirmed}</p>
                    ) : null
                }
            </FeeResult>
        </section>
    );
}

export default function Show(props: Props) {
    const base = proposalPath(props.opportunity.id);
    const href = `${base}/${props.proposal.id}`;
    const actions = availableActions(props);
    return (
        <ErpLayout compact firmName={props.firm.name} title={text.proposal}>
            <div className="mx-auto max-w-4xl space-y-4">
                <nav aria-label={text.title} className="flex flex-wrap justify-between gap-3">
                    <Link className={linkClass} href={base}>
                        {text.back}
                    </Link>
                    <Link className={linkClass} href={`${href}/imprimir`}>
                        {text.printView}
                    </Link>
                </nav>
                <div className={panelClass}>
                    <ProposalDocument {...props} />
                </div>
                {!!actions.length && <ActionForms href={href} actions={actions} />}
                {props.audit && <AuditPanel audit={props.audit} />}
            </div>
        </ErpLayout>
    );
}
