import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Button, Card, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '@/components/ui';

import { formatPlainDate } from '../agenda/dates';
import { textLinkClass } from '../law/cases/links';
import {
    examinationStatusLabels,
    hearingModeLabels,
    hearingStatusLabels,
    hearingStrings as t,
    hearingTypeLabels,
    labelOf,
} from '../../i18n/hearings';
import { formatCurrencyBRL } from '../../i18n/pt-BR';
import type { ExaminationView, HearingView } from './types';

function CaseLink({ id, title, number }: { id: number; title: string | null; number: string | null }) {
    return (
        <Link href={`/erp/juridico/cases/${id}`} className={`${textLinkClass} underline`}>
            {number ? `${number} — ${title ?? ''}` : (title ?? `#${id}`)}
        </Link>
    );
}

interface CardProps {
    id: string;
    title: string;
    empty: string;
    isEmpty: boolean;
    className?: string;
    children: ReactNode;
}

/** A solid card holding one agenda table (or its empty text). */
function TableCard({ id, title, empty, isEmpty, className, children }: CardProps) {
    return (
        <Card as="section" aria-labelledby={id} className={`p-6 ${className ?? ''}`}>
            <h2 id={id} className="mb-4 font-serif text-xl text-foreground">
                {title}
            </h2>
            {isEmpty ? <p className="text-sm text-foreground-muted">{empty}</p> : children}
        </Card>
    );
}

function HearingPlace({ hearing }: { hearing: HearingView }) {
    return (
        <TableCell className="text-foreground-muted">
            {labelOf(hearingModeLabels, hearing.mode)}
            {hearing.location && <span className="block break-words">{hearing.location}</span>}
            {hearing.link && (
                <a
                    href={hearing.link}
                    target="_blank"
                    rel="noreferrer noopener"
                    className={`${textLinkClass} block break-all underline`}
                >
                    {hearing.link}
                </a>
            )}
        </TableCell>
    );
}

function HearingRow({ hearing, onEdit }: { hearing: HearingView; onEdit?: (hearing: HearingView) => void }) {
    return (
        <TableRow>
            <TableCell className="font-medium tabular-nums">
                {formatPlainDate(hearing.date)} {hearing.start_time}
                {hearing.end_time ? `–${hearing.end_time}` : ''}
            </TableCell>
            <TableCell className="text-foreground-muted">{labelOf(hearingTypeLabels, hearing.hearing_type)}</TableCell>
            <TableCell>
                <CaseLink id={hearing.legal_case_id} title={hearing.case_title} number={hearing.case_number} />
            </TableCell>
            <HearingPlace hearing={hearing} />
            <TableCell className="text-foreground-muted">{hearing.responsible_name ?? '—'}</TableCell>
            <TableCell className="text-foreground-muted">{labelOf(hearingStatusLabels, hearing.status)}</TableCell>
            {onEdit && (
                <TableCell>
                    <Button
                        variant="secondary"
                        size="sm"
                        aria-label={`Editar audiência de ${formatPlainDate(hearing.date)}`}
                        onClick={() => onEdit(hearing)}
                    >
                        Editar
                    </Button>
                </TableCell>
            )}
        </TableRow>
    );
}

export function HearingsTable({
    hearings,
    onEdit,
}: {
    hearings: HearingView[];
    onEdit?: (hearing: HearingView) => void;
}) {
    return (
        <TableCard
            id="hearings-title"
            title={t.hearings}
            empty={t.noHearingsInPeriod}
            isEmpty={hearings.length === 0}
            className="mb-6"
        >
            <Table caption={t.hearings} captionHidden>
                <TableHead>
                    <tr>
                        <TableHeaderCell>{t.columns.date}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.type}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.case}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.place}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.responsible}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.status}</TableHeaderCell>
                        {onEdit && <TableHeaderCell>{t.columns.actions}</TableHeaderCell>}
                    </tr>
                </TableHead>
                <TableBody>
                    {hearings.map((hearing) => (
                        <HearingRow key={hearing.id} hearing={hearing} onEdit={onEdit} />
                    ))}
                </TableBody>
            </Table>
        </TableCard>
    );
}

function ExaminationWhen({ examination: e }: { examination: ExaminationView }) {
    return (
        <TableCell className="tabular-nums">
            {e.examination_date ? `${formatPlainDate(e.examination_date)} ${e.examination_time ?? ''}` : t.noDate}
            {e.examination_place && (
                <span className="block break-words text-foreground-muted">{e.examination_place}</span>
            )}
        </TableCell>
    );
}

function ExaminationRow({
    examination: e,
    onEdit,
}: {
    examination: ExaminationView;
    onEdit?: (examination: ExaminationView) => void;
}) {
    return (
        <TableRow>
            <ExaminationWhen examination={e} />
            <TableCell className="text-foreground-muted tabular-nums">
                {e.report_due_on ? formatPlainDate(e.report_due_on) : '—'}
            </TableCell>
            <TableCell className="text-foreground-muted">
                {e.expert_name}
                {e.specialty && <span className="block">{e.specialty}</span>}
            </TableCell>
            <TableCell>
                <CaseLink id={e.legal_case_id} title={e.case_title} number={e.case_number} />
            </TableCell>
            <TableCell className="text-foreground-muted tabular-nums">
                {e.fee_cents === null ? '—' : formatCurrencyBRL(e.fee_cents)}
            </TableCell>
            <TableCell className="text-foreground-muted">{labelOf(examinationStatusLabels, e.status)}</TableCell>
            {onEdit && (
                <TableCell>
                    <Button
                        variant="secondary"
                        size="sm"
                        aria-label={`Editar perícia: ${e.expert_name}`}
                        onClick={() => onEdit(e)}
                    >
                        Editar
                    </Button>
                </TableCell>
            )}
        </TableRow>
    );
}

export function ExaminationsTable({
    examinations,
    onEdit,
}: {
    examinations: ExaminationView[];
    onEdit?: (examination: ExaminationView) => void;
}) {
    return (
        <TableCard
            id="examinations-title"
            title={t.examinations}
            empty={t.noExaminationsInPeriod}
            isEmpty={examinations.length === 0}
        >
            <Table caption={t.examinations} captionHidden>
                <TableHead>
                    <tr>
                        <TableHeaderCell>{t.columns.examination}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.reportDue}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.expert}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.case}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.fee}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.status}</TableHeaderCell>
                        {onEdit && <TableHeaderCell>{t.columns.actions}</TableHeaderCell>}
                    </tr>
                </TableHead>
                <TableBody>
                    {examinations.map((examination) => (
                        <ExaminationRow key={examination.id} examination={examination} onEdit={onEdit} />
                    ))}
                </TableBody>
            </Table>
        </TableCard>
    );
}
