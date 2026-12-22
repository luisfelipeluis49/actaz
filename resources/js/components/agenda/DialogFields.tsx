import { useConfirm, Button, FormField, Select } from '../ui';
import { WIDE } from '../deadlines/FormDialog';
import { agendaStrings as t } from './strings';
import type { Area, CaseOption, MemberOption } from './types';

/** Fields and the way out shared by the task and appointment dialogs (#209). */

interface SelectFieldProps<T extends string> {
    id: string;
    label: string;
    value: T;
    error?: string;
    onChange: (value: T) => void;
}

export function AreaField({ id, label, value, error, onChange }: SelectFieldProps<Area>) {
    return (
        <FormField id={id} label={label} error={error} required>
            <Select value={value} onChange={(e) => onChange(e.target.value as Area)}>
                {(Object.keys(t.areas) as Area[]).map((area) => (
                    <option key={area} value={area}>
                        {t.areas[area]}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

export function MemberField({ members, ...props }: SelectFieldProps<string> & { members: MemberOption[] }) {
    return (
        <FormField id={props.id} label={props.label} error={props.error}>
            <Select value={props.value} onChange={(e) => props.onChange(e.target.value)}>
                <option value="">{t.task.noAssignee}</option>
                {members.map((member) => (
                    <option key={member.id} value={member.id}>
                        {member.name}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

export function CaseField({ cases, ...props }: SelectFieldProps<string> & { cases: CaseOption[] }) {
    return (
        <FormField id={props.id} label={props.label} error={props.error} className={WIDE}>
            <Select value={props.value} onChange={(e) => props.onChange(e.target.value)} className="truncate">
                <option value="">{t.task.noCase}</option>
                {cases.map((legalCase) => (
                    <option key={legalCase.id} value={legalCase.id}>
                        {legalCase.case_number ? `${legalCase.case_number} — ${legalCase.title}` : legalCase.title}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

/** Asks first, on top of the form, and leaves the form as it was when the answer is no. */
export function DeleteButton({ label, question, onDelete }: { label: string; question: string; onDelete: () => void }) {
    const confirm = useConfirm();
    const ask = async () => {
        const answer = {
            title: question,
            description: t.task.cannotUndo,
            confirmLabel: label,
            tone: 'danger',
        } as const;
        if (await confirm(answer)) onDelete();
    };
    return (
        <Button variant="ghost" onClick={ask} className="!text-danger-emphasis">
            {label}
        </Button>
    );
}
