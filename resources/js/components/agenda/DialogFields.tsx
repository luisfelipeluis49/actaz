import { Button, FormField, Select } from '../ui';
import { agendaStrings as t } from './strings';
import type { Area, CaseOption, MemberOption } from './types';

/** Shared fields and the action row of the task and appointment dialogs (#209). */

interface SelectFieldProps<T extends string> {
    id: string;
    label: string;
    value: T;
    error?: string;
    onChange: (value: T) => void;
}

export function AreaField({ id, label, value, error, onChange }: SelectFieldProps<Area>) {
    return (
        <FormField id={id} label={label} error={error}>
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
        <FormField id={props.id} label={props.label} error={props.error}>
            <Select value={props.value} onChange={(e) => props.onChange(e.target.value)}>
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

interface ActionsProps {
    onDelete?: () => void;
    onCancel: () => void;
    processing: boolean;
}

/** Excluir on the left (only when editing), Cancelar and Salvar on the right. Lives inside the form. */
export function DialogActions({ onDelete, onCancel, processing }: ActionsProps) {
    return (
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-4">
            <div>
                {onDelete && (
                    <Button variant="danger" onClick={onDelete}>
                        {t.actions.delete}
                    </Button>
                )}
            </div>
            <div className="flex gap-2">
                <Button variant="secondary" onClick={onCancel}>
                    {t.actions.cancel}
                </Button>
                <Button type="submit" disabled={processing}>
                    {t.actions.save}
                </Button>
            </div>
        </div>
    );
}
