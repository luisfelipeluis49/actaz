import { Head, Link } from '@inertiajs/react';

import { StandaloneShell } from '../../../../components/erp/StandaloneShell';
import { buttonClasses, Card } from '../../../../components/ui';
import { answerNotSavedText as t, FILING_BASE, formatDateTime } from '../../../../i18n/filingPackages';

interface Props {
    package_id: number;
    may_have_been_sent: boolean;
    accepted: boolean;
    protocol_number: string | null;
    secondary_protocol_number: string | null;
    court_filed_at: string | null;
    court_message: string | null;
    /** The number waits on the server and is recorded later. */
    kept_on_disk: boolean;
}

function CourtAnswer({ label, value }: { label: string; value: string }) {
    return (
        <div>
            <p className="text-sm text-foreground-muted">{label}</p>
            <p className="mt-1 text-xl font-semibold break-all text-foreground tabular-nums select-all">{value}</p>
        </div>
    );
}

function headline({ protocol_number, secondary_protocol_number, may_have_been_sent, kept_on_disk }: Props) {
    if (protocol_number || secondary_protocol_number) return kept_on_disk ? t.withNumber : t.onlyHere;
    return may_have_been_sent ? t.withoutNumber : t.notSent;
}

/**
 * What the court answered when the database refused to record it. The server sends only these props, without the shared
 * ones, so the page has no menu and must never use the ERP shell (`layoutFor.ts`).
 */
export default function AnswerNotSaved(props: Props) {
    const text = headline(props);
    const numberLabel = props.accepted ? t.acceptedLabel : t.numberLabel;
    return (
        <StandaloneShell>
            <Head title={text.title} />
            <main className="mx-auto flex min-h-dvh max-w-2xl flex-col justify-center px-4 py-16 sm:px-6">
                <h1 className="font-serif text-3xl leading-tight text-foreground">{text.title}</h1>
                <p className="mt-2 text-sm text-foreground-muted">{text.lead}</p>
                <Card className="mt-6 p-6">
                    <div role="alert" className="space-y-4">
                        {props.protocol_number && <CourtAnswer label={numberLabel} value={props.protocol_number} />}
                        {props.secondary_protocol_number && (
                            <CourtAnswer label={t.secondLabel} value={props.secondary_protocol_number} />
                        )}
                        {props.court_filed_at && (
                            <CourtAnswer label={t.courtTimeLabel} value={formatDateTime(props.court_filed_at)} />
                        )}
                        {props.court_message && (
                            <p className="text-sm break-words text-foreground">{t.courtMessage(props.court_message)}</p>
                        )}
                        <p className="text-sm text-foreground">{text.next}</p>
                    </div>
                    <Link
                        href={`${FILING_BASE}/${props.package_id}`}
                        className={buttonClasses('primary', 'md', 'mt-6')}
                    >
                        {text.open}
                    </Link>
                </Card>
            </main>
        </StandaloneShell>
    );
}
