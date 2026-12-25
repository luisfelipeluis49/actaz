import { formatTimestampBR } from '../../../i18n/cases';
import { Lively } from '../../motion';
import { formatPlainDateBR } from '../calculation';
import { changeLabel, type ChangeRow } from './changes';

function DateLine({ label, from, to }: { label: string; from: string; to: string }) {
    const same = from === to;
    return (
        <p className="text-[0.8125rem] tabular-nums">
            {label}: {formatPlainDateBR(from)}
            {same ? ' (sem mudança)' : <strong className="font-semibold"> → {formatPlainDateBR(to)}</strong>}
        </p>
    );
}

function Change({ change }: { change: ChangeRow }) {
    const { kind, changed_at, changed_by_name, reason } = change;
    return (
        <li className="list-none space-y-1 py-3.5">
            <p className="text-sm font-semibold">{changeLabel(kind)}</p>
            <p className="text-[0.8125rem] text-foreground-muted tabular-nums">
                {formatTimestampBR(changed_at)}, por {changed_by_name ?? 'ActaZ'}
            </p>
            {!kind.endsWith('cancelled') && (
                <>
                    <DateLine label="Prazo fatal" from={change.previous_fatal_deadline} to={change.fatal_deadline} />
                    <DateLine label="Prazo interno" from={change.previous_soft_deadline} to={change.soft_deadline} />
                </>
            )}
            {reason && (
                <p className="max-w-[75ch] text-sm leading-relaxed wrap-anywhere whitespace-pre-line">
                    Motivo: {reason}
                </p>
            )}
        </li>
    );
}

/** Every change of the dates, the newest first: old and new date, who and why. Nothing here is ever erased. */
export function ChangeHistory({ changes }: { changes: ChangeRow[] }) {
    return (
        <Lively className="relative -my-3.5 divide-y divide-border">
            {changes.map((change) => (
                <Change key={change.id} change={change} />
            ))}
        </Lively>
    );
}
