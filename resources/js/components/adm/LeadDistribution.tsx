import { useForm } from '@inertiajs/react';
import { leadDistribution as strings, practiceAreas } from '../../i18n/crm';

const button = 'rounded-md bg-slate-900 px-3 py-2 text-sm font-medium text-white disabled:opacity-60';

type Member = { id: number; name: string; practice_areas: string[] };

export default function LeadDistribution({ enabled, members }: { enabled: boolean; members: Member[] }) {
    const form = useForm({ enabled });
    return (
        <section className="mb-6 space-y-4 rounded-xl border border-slate-200 bg-white p-4">
            <h2 id="lead-distribution-heading" className="text-lg font-semibold">
                {strings.heading}
            </h2>
            <form
                aria-labelledby="lead-distribution-heading"
                className="space-y-3"
                onSubmit={(event) => {
                    event.preventDefault();
                    form.patch('/adm/lead-distribution', { preserveScroll: true });
                }}
            >
                <label className="flex items-center gap-2 font-medium">
                    <input
                        name="enabled"
                        type="checkbox"
                        checked={form.data.enabled}
                        aria-describedby="lead-distribution-description"
                        onChange={(event) => form.setData('enabled', event.target.checked)}
                    />
                    {strings.enabled}
                </label>
                <p id="lead-distribution-description" className="text-sm text-slate-600">
                    {strings.description}
                </p>
                {form.errors.enabled && <p role="alert">{form.errors.enabled}</p>}
                <button type="submit" className={button} disabled={!form.isDirty || form.processing}>
                    {strings.saveSetting}
                </button>
            </form>
            {members.map((member) => (
                <MemberAreas key={member.id} member={member} />
            ))}
        </section>
    );
}

function MemberAreas({ member }: { member: Member }) {
    const form = useForm({ practice_areas: member.practice_areas });
    const legendId = `member-areas-${member.id}`;
    return (
        <form
            aria-labelledby={legendId}
            className="space-y-3 border-t border-slate-200 pt-3"
            onSubmit={(event) => {
                event.preventDefault();
                form.patch(`/adm/users/${member.id}/practice-areas`, { preserveScroll: true });
            }}
        >
            <fieldset>
                <legend id={legendId} className="mb-2 font-medium">
                    {strings.memberAreas(member.name)}
                </legend>
                <div className="grid gap-2 sm:grid-cols-3">
                    {Object.entries(practiceAreas).map(([area, label]) => (
                        <label key={area} className="flex items-center gap-2 text-sm">
                            <input
                                name="practice_areas"
                                type="checkbox"
                                value={area}
                                checked={form.data.practice_areas.includes(area)}
                                onChange={(event) =>
                                    form.setData(
                                        'practice_areas',
                                        event.target.checked
                                            ? [...form.data.practice_areas, area]
                                            : form.data.practice_areas.filter((value) => value !== area),
                                    )
                                }
                            />
                            {label}
                        </label>
                    ))}
                </div>
            </fieldset>
            {form.errors.practice_areas && <p role="alert">{form.errors.practice_areas}</p>}
            <button type="submit" className={button} disabled={!form.isDirty || form.processing}>
                {strings.saveAreas}
            </button>
        </form>
    );
}
