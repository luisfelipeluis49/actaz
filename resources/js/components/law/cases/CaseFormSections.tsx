import { useState } from 'react';

import { Select } from '@/components/ui';

import {
    brazilianStates,
    caseInstanceLabels,
    casePhaseLabels,
    caseStatusLabels,
    caseTypeLabels,
    clientPoloOptions,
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

function NumberOrSubject({ legalCase: c, errors, judicial }: SectionProps & { judicial: boolean }) {
    return judicial ? (
        <TextField
            name="case_number"
            label="Número CNJ"
            errors={errors}
            hint="Formato NNNNNNN-DD.AAAA.J.TR.OOOO. Deixe em branco se o processo ainda não foi distribuído."
            className="md:col-span-2"
            inputMode="numeric"
            autoComplete="off"
            placeholder="0000000-00.0000.0.00.0000"
            defaultValue={c?.case_number ?? ''}
        />
    ) : (
        <TextField
            name="subject"
            label="Assunto"
            errors={errors}
            hint="Ex.: negociação contratual, consultoria, procedimento administrativo."
            required
            className="md:col-span-2"
            maxLength={255}
            defaultValue={c?.subject ?? ''}
        />
    );
}

interface IdentificationProps extends SectionProps {
    caseType: string;
    onCaseType: (value: string) => void;
    practiceAreas: Option[];
    members: { id: number; name: string }[];
}

function StatusAndTitle({ legalCase: c, errors }: SectionProps) {
    return (
        <>
            <SelectField
                name="status"
                label="Situação"
                errors={errors}
                required
                options={labelOptions(caseStatusLabels)}
                defaultValue={c?.status ?? 'active'}
            />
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
}: IdentificationProps) {
    return (
        <Fieldset legend="Identificação">
            <div className="grid gap-4 md:grid-cols-2">
                <CaseTypeField errors={errors} caseType={caseType} onCaseType={onCaseType} />
                <StatusAndTitle legalCase={c} errors={errors} />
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
}: SectionProps & Omit<PartiesProps, 'judicial'>) {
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

function DatesAndNotes({ legalCase: c, errors }: SectionProps) {
    return (
        <>
            <TextField
                name="opened_on"
                label="Data de abertura"
                errors={errors}
                type="date"
                defaultValue={c?.opened_on ?? ''}
            />
            <TextField
                name="closed_on"
                label="Data de encerramento"
                errors={errors}
                hint="Preenchida automaticamente com a data de hoje ao encerrar ou arquivar sem data."
                type="date"
                defaultValue={c?.closed_on ?? ''}
            />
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

export function PartiesSection({ legalCase: c, suggestion, errors, judicial, clients, clientPolos }: PartiesProps) {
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
                <DatesAndNotes legalCase={c} errors={errors} />
            </div>
        </Fieldset>
    );
}

export function SealedSection({ sealed }: { sealed: boolean }) {
    return (
        <Fieldset legend="Sigilo" tone="warning">
            <div className="flex items-start gap-3">
                {/* A sealed case is unsealed only by lifting the secrecy on the dossier (#105). */}
                {sealed && <input type="hidden" name="is_sealed" value="1" />}
                <input
                    id="case-is_sealed"
                    name={sealed ? undefined : 'is_sealed'}
                    type="checkbox"
                    value="1"
                    defaultChecked={sealed}
                    disabled={sealed}
                    aria-describedby="case-is_sealed-hint"
                    className="ax-focus-ring mt-1 size-4 rounded border-border-strong accent-primary"
                />
                <div>
                    <label htmlFor="case-is_sealed" className="text-sm font-medium text-foreground">
                        Tramita em segredo de justiça (art. 189 do CPC)
                    </label>
                    <p id="case-is_sealed-hint" className="mt-1 text-xs text-warning-emphasis">
                        Somente os membros autorizados e os administradores do escritório verão este processo (sigilo
                        estrito, ativado automaticamente). Ao marcar, você e o responsável são autorizados
                        automaticamente, e título, número CNJ, assunto, parte contrária, descrição e publicações do
                        processo passam a ser armazenados criptografados. O sigilo estrito pode ser relaxado no dossiê
                        para incluir os sócios.
                    </p>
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
