import { useForm } from '@inertiajs/react';

import { leadDistribution as strings, practiceAreas } from '../../i18n/crm';
import { Button, Card } from '../ui';
import { checkClass, errorText, mutedText } from './AdmUi';

type Member = { id: number; name: string; practice_areas: string[] };

export default function LeadDistribution({ enabled, members }: { enabled: boolean; members: Member[] }) {
    return (
        <Card as="section" className="mb-6 space-y-4 p-5">
            <h2 id="lead-distribution-heading" className="font-serif text-xl text-foreground">
                {strings.heading}
            </h2>
            <EnabledForm enabled={enabled} />
            {members.map((member) => (
                <MemberAreas key={member.id} member={member} />
            ))}
        </Card>
    );
}

function EnabledForm({ enabled }: { enabled: boolean }) {
    const form = useForm({ enabled });
    return (
        <form
            aria-labelledby="lead-distribution-heading"
            className="space-y-3"
            onSubmit={(event) => {
                event.preventDefault();
                form.patch('/adm/lead-distribution', { preserveScroll: true });
            }}
        >
            <label className="flex items-center gap-2 font-medium text-foreground">
                <input
                    name="enabled"
                    type="checkbox"
                    className={checkClass}
                    checked={form.data.enabled}
                    aria-describedby="lead-distribution-description"
                    onChange={(event) => form.setData('enabled', event.target.checked)}
                />
                {strings.enabled}
            </label>
            <p id="lead-distribution-description" className={mutedText}>
                {strings.description}
            </p>
            {form.errors.enabled && (
                <p role="alert" className={errorText}>
                    {form.errors.enabled}
                </p>
            )}
            <Button type="submit" disabled={!form.isDirty || form.processing}>
                {strings.saveSetting}
            </Button>
        </form>
    );
}

function MemberAreas({ member }: { member: Member }) {
    const form = useForm({ practice_areas: member.practice_areas });
    const legendId = `member-areas-${member.id}`;
    const toggle = (area: string, checked: boolean) =>
        form.setData(
            'practice_areas',
            checked ? [...form.data.practice_areas, area] : form.data.practice_areas.filter((value) => value !== area),
        );
    return (
        <form
            aria-labelledby={legendId}
            className="space-y-3 border-t border-border pt-3"
            onSubmit={(event) => {
                event.preventDefault();
                form.patch(`/adm/users/${member.id}/practice-areas`, { preserveScroll: true });
            }}
        >
            <fieldset>
                <legend id={legendId} className="mb-2 font-medium text-foreground">
                    {strings.memberAreas(member.name)}
                </legend>
                <AreaChoices selected={form.data.practice_areas} onToggle={toggle} />
            </fieldset>
            {form.errors.practice_areas && (
                <p role="alert" className={errorText}>
                    {form.errors.practice_areas}
                </p>
            )}
            <Button type="submit" disabled={!form.isDirty || form.processing}>
                {strings.saveAreas}
            </Button>
        </form>
    );
}

function AreaChoices({ selected, onToggle }: { selected: string[]; onToggle: (area: string, on: boolean) => void }) {
    return (
        <div className="grid gap-2 sm:grid-cols-3">
            {Object.entries(practiceAreas).map(([area, label]) => (
                <label key={area} className="flex items-center gap-2 text-sm text-foreground">
                    <input
                        name="practice_areas"
                        type="checkbox"
                        className={checkClass}
                        value={area}
                        checked={selected.includes(area)}
                        onChange={(event) => onToggle(area, event.target.checked)}
                    />
                    {label}
                </label>
            ))}
        </div>
    );
}
