import { Head, Link } from '@inertiajs/react';

import { buttonClasses, Card } from '../../../../components/ui';
import { answerNotSavedText as t, FILING_BASE } from '../../../../i18n/filingPackages';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    package_id: number;
    may_have_been_sent: boolean;
    accepted: boolean;
    protocol_number: string | null;
    secondary_protocol_number: string | null;
    court_message: string | null;
    /** The number waits on the server and is recorded later. */
    kept_on_disk: boolean;
}

function CourtNumber({ label, value }: { label: string; value: string }) {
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

/** What the court answered when the database refused to record it. */
export default function AnswerNotSaved(props: Props) {
    const text = headline(props);
    const numberLabel = props.accepted ? t.acceptedLabel : t.numberLabel;
    return (
        <ErpLayout title={text.title} description={text.lead}>
            <Head title={text.title} />
            <Card className="mt-6 max-w-2xl p-6">
                <div role="alert" className="space-y-4">
                    {props.protocol_number && <CourtNumber label={numberLabel} value={props.protocol_number} />}
                    {props.secondary_protocol_number && (
                        <CourtNumber label={t.secondLabel} value={props.secondary_protocol_number} />
                    )}
                    {props.court_message && (
                        <p className="text-sm break-words text-foreground">{t.courtMessage(props.court_message)}</p>
                    )}
                    <p className="text-sm text-foreground">{text.next}</p>
                </div>
                <Link href={`${FILING_BASE}/${props.package_id}`} className={buttonClasses('primary', 'md', 'mt-6')}>
                    {text.open}
                </Link>
            </Card>
        </ErpLayout>
    );
}
