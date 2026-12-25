import { useState } from 'react';

import { Select } from '@/components/ui';

import { closingDateText } from '../../../i18n/case-access';
import {
    brazilianStates,
    caseInstanceLabels,
    casePhaseLabels,
    caseStatusLabels,
    caseTypeLabels,
    clientPoloOptions,
    dayInSaoPaulo,
} from '../../../i18n/cases';
import {
    CaseField,
    type CaseSuggestion,
    type CaseView,
    type Errors,
    Fieldset,
    labelOptions,
    SelectField,
    TextareaField,
    TextField,
} from './CaseFormFields';
import CaseNumberField from './CaseNumberField';

const hasEnded = (status: string) => status === 'closed' || status === 'archived';

type Option = { value: string; label: string };
const people = (list: { id: number; name: string }[]): Option[] =>
    list.map((item) => ({ value: String(item.id), label: item.name }));

interface SectionProps {
    legalCase: CaseView | null;
    suggestion?: CaseSuggestion | null;
    errors: Errors;
}

function CaseTypeField({
    errors,
    caseType,
    onCaseType,
}: {
    errors: Errors;
    caseType: string;
    onCaseType: (value: string) => void;
}) {
    return (
        <CaseField name="case_type" label="Tipo do caso" errors={errors} required>
            <Select
                name="case_type"
                value={caseType}
                onChange={(event) => onCaseType(event.target.value)}
                options={labelOptions(caseTypeLabels)}
            />
        </CaseField>
    );
}

/** A judicial case shows its subject only while its text is unreadable: what is typed then replaces all of it (#519). */
function NumberOrSubject({ legalCase: c, errors, judicial }: SectionProps & { judicial: boolean }) {
    return (
        <>
            {judicial && <CaseNumberField caseId={c?.id ?? null} stored={c?.case_number ?? ''} errors={errors} />}
            {(!judicial || c?.has_unreadable_text) && (
                <TextField
                    name="subject"
                    label="Assunto"
                    errors={errors}
                    hint={
                        judicial ? undefined : 'Ex.: negociação contratual, consultoria, procedimento administrativo.'
                    }
                    required={!judicial}
                    className="md:col-span-2"
                    maxLength={255}
                    defaultValue={c?.subject ?? ''}
                />
            )}
        </>
    );
}

/** The state of the case, which also decides whether it has a closing date. */
interface StatusProps {
    status: string;
    onStatus: (value: string) => void;
}

interface IdentificationProps extends SectionProps, StatusProps {
    caseType: string;
    onCaseType: (value: string) => void;
    practiceAreas: Option[];
    members: { id: number; name: string }[];
}

function StatusAndTitle({ legalCase: c, errors, status, onStatus }: SectionProps & StatusProps) {
    return (
        <>
            <CaseField name="status" label="Situação" errors={errors} required>
                <Select
                    name="status"
                    value={status}
                    onChange={(event) => onStatus(event.target.value)}
                    options={labelOptions(caseStatusLabels)}
                />
            </CaseField>
            <TextField
                name="title"
                label="Título"
                errors={errors}
                required
                className="md:col-span-2"
                maxLength={255}
                defaultValue={c?.title ?? ''}
            />
        </>
    );
}

/** The hint about the suggested area goes away when the person chooses another one. */
function PracticeAreaField({
    legalCase: c,
    suggestion,
    errors,
    practiceAreas,
}: SectionProps & Pick<IdentificationProps, 'practiceAreas'>) {
    const suggested = suggestion?.practice_area ?? '';
    const [isSuggested, setIsSuggested] = useState(suggested !== '');
    return (
        <SelectField
            name="practice_area"
            label="Área de atuação"
            errors={errors}
            hint={isSuggested ? 'Sugerida pela área da oportunidade. Confira antes de salvar.' : undefined}
            placeholder="Não informada"
            options={practiceAreas}
            defaultValue={c?.practice_area ?? suggested}
            onChange={(event) => setIsSuggested(suggested !== '' && event.currentTarget.value === suggested)}
        />
    );
}

function AreaAndResponsible({
    legalCase: c,
    suggestion,
    errors,
    practiceAreas,
    members,
}: SectionProps & Pick<IdentificationProps, 'practiceAreas' | 'members'>) {
    return (
        <>
            <PracticeAreaField legalCase={c} suggestion={suggestion} errors={errors} practiceAreas={practiceAreas} />
            <SelectField
                name="responsible_user_id"
                label="Responsável"
                errors={errors}
                placeholder="Sem responsável"
                options={people(members)}
                defaultValue={c?.responsible_user_id ?? ''}
            />
        </>
    );
}

export function IdentificationSection({
    legalCase: c,
    suggestion,
    errors,
    caseType,
    onCaseType,
    practiceAreas,
    members,
    ...status
}: IdentificationProps) {
    return (
        <Fieldset legend="Identificação">
            <div className="grid gap-4 md:grid-cols-2">
                <CaseTypeField errors={errors} caseType={caseType} onCaseType={onCaseType} />
                <StatusAndTitle legalCase={c} errors={errors} {...status} />
                <NumberOrSubject legalCase={c} errors={errors} judicial={caseType === 'judicial'} />
                <AreaAndResponsible
                    legalCase={c}
                    suggestion={suggestion}
                    errors={errors}
                    practiceAreas={practiceAreas}
                    members={members}
                />
            </div>
        </Fieldset>
    );
}

const unknown = 'Não informada';

function CourtSelects({ legalCase: c, errors }: SectionProps) {
    return (
        <>
            <SelectField
                name="state"
                label="UF"
                errors={errors}
                placeholder={unknown}
                options={brazilianStates.map((uf) => ({ value: uf, label: uf }))}
                defaultValue={c?.state ?? ''}
            />
            <SelectField
                name="instance"
                label="Instância"
                errors={errors}
                placeholder={unknown}
                options={labelOptions(caseInstanceLabels)}
                defaultValue={c?.instance ?? ''}
            />
            <SelectField
                name="phase"
                label="Fase"
                errors={errors}
                placeholder={unknown}
                options={labelOptions(casePhaseLabels)}
                defaultValue={c?.phase ?? ''}
            />
        </>
    );
}

export function CourtSection({ legalCase: c, errors }: SectionProps) {
    return (
        <Fieldset legend="Juízo">
            <div className="grid gap-4 md:grid-cols-2">
                <TextField
                    name="court"
                    label="Tribunal"
                    errors={errors}
                    placeholder="Ex.: TJSP"
                    defaultValue={c?.court ?? ''}
                />
                <TextField
                    name="court_unit"
                    label="Vara / órgão julgador"
                    errors={errors}
                    defaultValue={c?.court_unit ?? ''}
                />
                <TextField name="district" label="Comarca / foro" errors={errors} defaultValue={c?.district ?? ''} />
                <CourtSelects legalCase={c} errors={errors} />
            </div>
        </Fieldset>
    );
}

interface PartiesProps extends SectionProps {
    judicial: boolean;
    status: string;
    clients: { id: number; name: string }[];
    clientPolos: string[];
}

/** Client, their side (polo, #198) and the opposing party. */
function ClientAndSides({
    legalCase: c,
    suggestion,
    errors,
    clients,
    clientPolos,
}: SectionProps & Omit<PartiesProps, 'judicial' | 'status'>) {
    return (
        <>
            <SelectField
                name="contact_id"
                label="Cliente"
                errors={errors}
                placeholder="Não vinculado"
                options={people(clients)}
                defaultValue={c?.contact_id ?? suggestion?.contact_id ?? ''}
            />
            <SelectField
                name="client_polo"
                label="Polo do cliente"
                errors={errors}
                hint="Lado do cliente no processo. Usado para separar as estatísticas de êxito da jurimetria."
                placeholder="Não informado"
                options={clientPoloOptions(clientPolos)}
                defaultValue={c?.client_polo ?? ''}
            />
            <TextField
                name="opposing_party"
                label="Parte contrária"
                errors={errors}
                defaultValue={c?.opposing_party ?? ''}
            />
        </>
    );
}

/** Only a case that ended has a closing date. It proposes today, or shows that an old one is missing. */
function ClosedOnField({ legalCase: c, errors, status }: SectionProps & { status: string }) {
    if (!hasEnded(status)) return null;
    const endedBefore = c !== null && hasEnded(c.status);
    const missing = endedBefore && c.closed_on === null;
    return (
        <TextField
            name="closed_on"
            label={closingDateText.label}
            errors={errors}
            hint={missing ? closingDateText.missing : closingDateText.hint}
            type="date"
            max={dayInSaoPaulo()}
            defaultValue={endedBefore ? (c.closed_on ?? '') : dayInSaoPaulo()}
        />
    );
}

function DatesAndNotes({ legalCase: c, errors, status }: SectionProps & { status: string }) {
    return (
        <>
            <TextField
                name="opened_on"
                label="Data de abertura"
                errors={errors}
                type="date"
                defaultValue={c?.opened_on ?? ''}
            />
            <ClosedOnField legalCase={c} errors={errors} status={status} />
            <TextareaField
                name="description"
                label="Descrição / observações"
                errors={errors}
                className="md:col-span-2"
                defaultValue={c?.description ?? ''}
            />
        </>
    );
}

export function PartiesSection({
    legalCase: c,
    suggestion,
    errors,
    judicial,
    status,
    clients,
    clientPolos,
}: PartiesProps) {
    return (
        <Fieldset legend="Partes e valores">
            <div className="grid gap-4 md:grid-cols-2">
                <ClientAndSides
                    legalCase={c}
                    suggestion={suggestion}
                    errors={errors}
                    clients={clients}
                    clientPolos={clientPolos}
                />
                <TextField
                    name="cause_value"
                    label={judicial ? 'Valor da causa (R$)' : 'Valor envolvido (R$)'}
                    errors={errors}
                    hint="Use vírgula para os centavos, por exemplo 1.234,56."
                    inputMode="decimal"
                    defaultValue={c?.cause_value ?? ''}
                />
                <DatesAndNotes legalCase={c} errors={errors} status={status} />
            </div>
        </Fieldset>
    );
}

interface SealedProps {
    sealed: boolean;
    onSeal: (sealed: boolean) => void;
    error?: string;
}

function SealedCheckbox({ sealed, onSeal, error }: SealedProps) {
    return (
        <>
            {/* A sealed case is unsealed only by lifting the secrecy on the dossier (#105). */}
            {sealed && <input type="hidden" name="is_sealed" value="1" />}
            <input
                id="case-is_sealed"
                name={sealed ? undefined : 'is_sealed'}
                type="checkbox"
                value="1"
                defaultChecked={sealed}
                disabled={sealed}
                onChange={(event) => onSeal(event.target.checked)}
                aria-invalid={Boolean(error) || undefined}
                aria-describedby={error ? 'case-is_sealed-hint case-is_sealed-error' : 'case-is_sealed-hint'}
                className="ax-focus-ring mt-1 size-4 rounded border-border-strong accent-primary"
            />
        </>
    );
}

export function SealedSection(props: SealedProps) {
    const { sealed, error } = props;
    return (
        <Fieldset legend="Sigilo" tone="warning">
            <div className="flex items-start gap-3">
                <SealedCheckbox {...props} />
                <div>
                    <label htmlFor="case-is_sealed" className="text-sm font-medium text-foreground">
                        Tramita em segredo de justiça (art. 189 do CPC)
                    </label>
                    <p id="case-is_sealed-hint" className="mt-1 text-xs text-warning-emphasis">
                        Somente os membros autorizados e os administradores do escritório verão este processo (sigilo
                        estrito, ativado automaticamente). Ao marcar, você e o responsável são autorizados
                        automaticamente (se o processo já tinha uma equipe, ela continua autorizada), e título, número
                        CNJ, assunto, parte contrária, descrição e publicações do processo passam a ser armazenados
                        criptografados. O sigilo estrito pode ser relaxado no dossiê para incluir os sócios.
                    </p>
                    {error && (
                        <p id="case-is_sealed-error" className="mt-1 text-sm font-medium text-danger">
                            {error}
                        </p>
                    )}
                    {sealed && (
                        <p className="mt-1 text-xs font-medium text-warning-emphasis">
                            Para retirar o sigilo, registre o levantamento (data e decisão) no painel “Sigilo e
                            credenciais” do dossiê e confirme a liberação.
                        </p>
                    )}
                </div>
            </div>
        </Fieldset>
    );
}
