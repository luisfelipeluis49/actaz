import { useId } from 'react';

import { scheduleText } from '../../../i18n/relatorios';
import { FormField, Input, Select } from '../../ui';
import { tabLabel } from './format';
import { FREQUENCIES, type Member, type ScheduleFormData, usesResponsible } from './schedule-format';

const fields = scheduleText.fields;

export type FieldErrors = Partial<Record<keyof ScheduleFormData, string>>;

export interface FieldProps {
    data: ScheduleFormData;
    setData: <K extends keyof ScheduleFormData>(key: K, value: ScheduleFormData[K]) => void;
    errors: FieldErrors;
}

export function NameAndTabFields({ data, setData, errors, tabs }: FieldProps & { tabs: string[] }) {
    return (
        <>
            <FormField label={fields.name} error={errors.name} required className="sm:col-span-2">
                <Input
                    name="name"
                    maxLength={120}
                    autoComplete="off"
                    value={data.name}
                    onChange={(e) => setData('name', e.target.value)}
                />
            </FormField>
            <FormField label={fields.reportTab} error={errors.report_tab} required>
                <Select
                    name="report_tab"
                    value={data.report_tab}
                    onChange={(e) => setData('report_tab', e.target.value)}
                >
                    {tabs.map((tab) => (
                        <option key={tab} value={tab}>
                            {tabLabel(tab)}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField label={fields.periodMonths} hint={fields.periodHint} error={errors.period_months} required>
                <Input
                    name="period_months"
                    type="number"
                    inputMode="numeric"
                    min={1}
                    max={36}
                    value={data.period_months}
                    onChange={(e) => setData('period_months', e.target.value)}
                />
            </FormField>
        </>
    );
}

function DayField({ data, setData, errors }: FieldProps) {
    if (data.frequency === 'weekly') {
        return (
            <FormField label={fields.dayOfWeek} error={errors.day_of_week} required>
                <Select
                    name="day_of_week"
                    value={data.day_of_week}
                    onChange={(e) => setData('day_of_week', e.target.value)}
                >
                    {scheduleText.weekdays.map((day, index) => (
                        <option key={day} value={index}>
                            {day}
                        </option>
                    ))}
                </Select>
            </FormField>
        );
    }
    if (data.frequency === 'monthly') {
        return (
            <FormField label={fields.dayOfMonth} hint={fields.dayOfMonthHint} error={errors.day_of_month} required>
                <Input
                    name="day_of_month"
                    type="number"
                    inputMode="numeric"
                    min={1}
                    max={28}
                    value={data.day_of_month}
                    onChange={(e) => setData('day_of_month', e.target.value)}
                />
            </FormField>
        );
    }
    return null;
}

export function CadenceFields(props: FieldProps) {
    const { data, setData, errors } = props;
    return (
        <>
            <FormField label={fields.frequency} error={errors.frequency} required>
                <Select name="frequency" value={data.frequency} onChange={(e) => setData('frequency', e.target.value)}>
                    {FREQUENCIES.map((frequency) => (
                        <option key={frequency} value={frequency}>
                            {scheduleText.frequencies[frequency]}
                        </option>
                    ))}
                </Select>
            </FormField>
            <DayField {...props} />
        </>
    );
}

export function ResponsibleField({ data, setData, errors, members }: FieldProps & { members: Member[] }) {
    const enabled = usesResponsible(data.report_tab);
    return (
        <FormField
            label={fields.responsible}
            hint={enabled ? fields.responsibleHint : fields.responsibleUnavailable}
            error={enabled ? errors.responsible_user_id : undefined}
            className="sm:col-span-2"
        >
            <Select
                name="responsible_user_id"
                value={enabled ? data.responsible_user_id : ''}
                disabled={!enabled}
                onChange={(e) => setData('responsible_user_id', e.target.value)}
            >
                <option value="">{fields.allMembers}</option>
                {members.map((member) => (
                    <option key={member.id} value={member.id}>
                        {member.name}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

function toggle(ids: number[], id: number, checked: boolean): number[] {
    return checked ? [...ids.filter((value) => value !== id), id] : ids.filter((value) => value !== id);
}

function RecipientOption({
    member,
    selected,
    setData,
}: {
    member: Member;
    selected: number[];
    setData: FieldProps['setData'];
}) {
    return (
        <li>
            <label className="flex min-h-11 cursor-pointer items-center gap-2 rounded-control px-2 text-sm text-foreground hover:bg-surface">
                <input
                    type="checkbox"
                    name="recipient_user_ids"
                    value={member.id}
                    checked={selected.includes(member.id)}
                    onChange={(e) => setData('recipient_user_ids', toggle(selected, member.id, e.target.checked))}
                    className="ax-focus-ring size-4 accent-primary"
                />
                <span className="min-w-0 break-words">{member.name}</span>
            </label>
        </li>
    );
}

/** Multi-select of recipients: a fieldset of checkboxes, with hint and error linked to the group. */
export function RecipientsFieldset({ data, setData, errors, members }: FieldProps & { members: Member[] }) {
    const id = useId();
    const hintId = `${id}-hint`;
    const errorId = `${id}-error`;
    const error = errors.recipient_user_ids;
    return (
        <fieldset
            aria-describedby={error ? `${errorId} ${hintId}` : hintId}
            aria-invalid={error ? true : undefined}
            className="flex flex-col gap-2 sm:col-span-2"
        >
            <legend className="text-sm font-medium text-foreground">
                {fields.recipients}
                <span aria-hidden="true" className="ml-0.5 text-danger">
                    *
                </span>
            </legend>
            <p id={hintId} className="text-sm text-foreground-muted">
                {fields.recipientsHint}
            </p>
            <ul className="grid gap-1 rounded-control border border-border bg-surface-subtle p-2 sm:grid-cols-2">
                {members.map((member) => (
                    <RecipientOption
                        key={member.id}
                        member={member}
                        selected={data.recipient_user_ids}
                        setData={setData}
                    />
                ))}
            </ul>
            {error && (
                <p id={errorId} role="alert" className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </fieldset>
    );
}
