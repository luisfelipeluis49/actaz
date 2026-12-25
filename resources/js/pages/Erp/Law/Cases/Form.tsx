import { Form, Head, Link } from '@inertiajs/react';
import { type ReactNode, type SyntheticEvent, useRef, useState } from 'react';

import { Reveal } from '@/components/motion';
import { Button, buttonClasses, Notice } from '@/components/ui';

import { LeadLink } from '../../../../components/deadlines/surface';

import CaseAccessSection from '../../../../components/law/cases/CaseAccessFields';
import type { CaseSuggestion, CaseView } from '../../../../components/law/cases/CaseFormFields';
import {
    CourtSection,
    IdentificationSection,
    PartiesSection,
    SealedSection,
} from '../../../../components/law/cases/CaseFormSections';
import { retentionIsOver, useOldClosingDate } from '../../../../components/law/cases/oldClosingDate';
import type { OpenLevel } from '../../../../i18n/case-access';
import { dayInSaoPaulo } from '../../../../i18n/cases';
import { unreadableText } from '../../../../i18n/unreadable';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    legal_case: CaseView | null;
    suggestion: CaseSuggestion | null;
    clients: { id: number; name: string }[];
    members: { id: number; name: string }[];
    practice_areas: { value: string; label: string }[];
    client_polos: string[];
    can_manage_sealed: boolean;
    default_level: OpenLevel;
    team_candidates: { id: number; name: string }[];
}

/** Somebody saved the case after this page was opened. The typed text stays, and the current case is one click away. */
function StaleNotice({ message, editHref }: { message: string; editHref: string }) {
    return (
        <Notice tone="danger" role="alert">
            {message}{' '}
            <a
                href={editHref}
                target="_blank"
                rel="noreferrer"
                className="ax-focus-ring rounded-control font-medium underline underline-offset-2"
            >
                Abrir a versão atual em outra aba
            </a>
        </Notice>
    );
}

/** What the case was when this page was opened: a refused save brings fresh props, and they may not replace it. */
function OpenedVersion({ legalCase }: { legalCase: CaseView }) {
    const [updatedAt] = useState(legalCase.updated_at);
    return <input type="hidden" name="updated_at" value={updatedAt} />;
}

/** Tells the server that the empty fields of the text are no mistake, and the person what filling them in does. */
function UnreadableNotice({ judicial }: { judicial: boolean }) {
    return (
        <Notice tone="warning" title={unreadableText.caseTitle}>
            <input type="hidden" name="keeps_unreadable_text" value="1" />
            <p>{unreadableText.caseForm}</p>
            {judicial && <p className="mt-2">{unreadableText.caseNotSearched}</p>}
        </Notice>
    );
}

function ErrorSummary() {
    return (
        <Notice tone="danger" role="alert">
            Revise os campos destacados antes de salvar.
        </Notice>
    );
}

/** Why the last save was refused, and the version of the case that the next one goes with. */
function FormNotice({ legalCase, errors }: { legalCase: CaseView | null; errors: Record<string, string> }) {
    const stale = legalCase && errors.updated_at;
    return (
        <>
            {legalCase && <OpenedVersion legalCase={legalCase} />}
            {stale && <StaleNotice message={stale} editHref={`/erp/juridico/cases/${legalCase.id}/editar`} />}
            {!stale && Object.keys(errors).length > 0 && <ErrorSummary />}
        </>
    );
}

function FormActions({ processing, cancelHref }: { processing: boolean; cancelHref: string }) {
    return (
        <div className="flex gap-3">
            <Button type="submit" size="lg" disabled={processing}>
                {processing ? 'Salvando…' : 'Salvar'}
            </Button>
            <Link href={cancelHref} className={buttonClasses('secondary', 'lg')}>
                Cancelar
            </Link>
        </div>
    );
}

interface BodyProps extends Omit<Props, 'firm'> {
    errors: Record<string, string>;
    processing: boolean;
    caseType: string;
    onCaseType: (value: string) => void;
    cancelHref: string;
}

function CaseFormBody({ legal_case, suggestion, errors, processing, caseType, onCaseType, ...props }: BodyProps) {
    const section = { legalCase: legal_case, suggestion, errors };
    const judicial = caseType === 'judicial';
    const [status, setStatus] = useState(legal_case?.status ?? 'active');
    const [sealed, setSealed] = useState(legal_case?.is_sealed ?? false);
    return (
        <>
            <FormNotice legalCase={legal_case} errors={errors} />
            {legal_case?.has_unreadable_text && <UnreadableNotice judicial={legal_case.case_type === 'judicial'} />}
            <IdentificationSection
                {...section}
                caseType={caseType}
                onCaseType={onCaseType}
                status={status}
                onStatus={setStatus}
                practiceAreas={props.practice_areas}
                members={props.members}
            />
            {judicial && (
                <Reveal>
                    <CourtSection {...section} />
                </Reveal>
            )}
            <PartiesSection
                {...section}
                judicial={judicial}
                status={status}
                clients={props.clients}
                clientPolos={props.client_polos}
            />
            {legal_case === null && !sealed && (
                <CaseAccessSection defaultLevel={props.default_level} people={props.team_candidates} errors={errors} />
            )}
            {props.can_manage_sealed && (
                <SealedSection sealed={legal_case?.is_sealed ?? false} onSeal={setSealed} error={errors.is_sealed} />
            )}
            <FormActions processing={processing} cancelHref={props.cancelHref} />
        </>
    );
}

/** Holds the form back while the person confirms a new closing date that ends the retention at once. */
function useClosingDateGuard(stored: string | null) {
    const confirmOld = useOldClosingDate();
    const confirmed = useRef('');
    return async (event: SyntheticEvent) => {
        const form = event.target as HTMLFormElement;
        const day = form.querySelector<HTMLInputElement>('[name="closed_on"]')?.value ?? '';
        if (day === stored || day === confirmed.current || !retentionIsOver(day, dayInSaoPaulo())) return;
        event.preventDefault();
        event.stopPropagation();
        if (!(await confirmOld())) return;
        confirmed.current = day;
        form.requestSubmit();
    };
}

function ClosingDateGuard({ stored, children }: { stored: string | null; children: ReactNode }) {
    return <div onSubmitCapture={useClosingDateGuard(stored)}>{children}</div>;
}

export default function CaseForm({ firm, ...props }: Props) {
    const { legal_case } = props;
    const editing = legal_case !== null;
    const [caseType, setCaseType] = useState(legal_case?.case_type ?? 'judicial');
    const title = editing ? 'Editar caso' : 'Novo caso';
    const cancelHref = editing ? `/erp/juridico/cases/${legal_case.id}` : '/erp/juridico/processos';

    return (
        <ErpLayout
            firmName={firm.name}
            title={title}
            lead={<LeadLink href={cancelHref}>{editing ? '‹ Voltar ao processo' : '‹ Voltar aos processos'}</LeadLink>}
        >
            <Head title={`${title} — ActaZ`} />
            <ClosingDateGuard stored={legal_case?.closed_on ?? null}>
                <Form
                    action={editing ? `/erp/juridico/cases/${legal_case.id}` : '/erp/juridico/processos'}
                    method={editing ? 'put' : 'post'}
                    className="max-w-4xl space-y-6"
                    noValidate
                >
                    {({ errors, processing }) => (
                        <CaseFormBody
                            {...props}
                            errors={errors}
                            processing={processing}
                            caseType={caseType}
                            onCaseType={setCaseType}
                            cancelHref={cancelHref}
                        />
                    )}
                </Form>
            </ClosingDateGuard>
        </ErpLayout>
    );
}
