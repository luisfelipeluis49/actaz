import { useState } from 'react';

import { accessText as text, type OpenLevel } from '../../../i18n/case-access';
import { type Errors, Fieldset } from './CaseFormFields';
import { checkboxClass } from './CheckLine';
import LevelChoice from './LevelChoice';

interface Props {
    /** The firm's level for new cases. */
    defaultLevel: OpenLevel;
    people: { id: number; name: string }[];
    errors: Errors;
}

function Team({ people, error }: { people: Props['people']; error?: string }) {
    if (people.length === 0) return <p className="text-sm text-foreground-muted">{text.noTeam}</p>;
    return (
        <fieldset aria-describedby="case-team-hint">
            <legend className="text-sm font-medium text-foreground">{text.team}</legend>
            <p id="case-team-hint" className="mt-0.5 text-[0.8125rem] text-foreground-muted">
                {text.teamHint}
            </p>
            <div className="mt-3 grid gap-x-6 gap-y-2.5 sm:grid-cols-2">
                {people.map(({ id, name }) => (
                    <label key={id} className="flex items-center gap-2.5 text-sm text-foreground">
                        <input type="checkbox" name="member_ids[]" value={id} className={checkboxClass} />
                        {name}
                    </label>
                ))}
            </div>
            {error && (
                <p role="alert" className="mt-2 text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </fieldset>
    );
}

/** Level and team of a new case. A sealed case has its own list of people, so this section goes away for it. */
export default function CaseAccessSection({ defaultLevel, people, errors }: Props) {
    const [level, setLevel] = useState(defaultLevel);
    return (
        <Fieldset legend={text.formLegend}>
            <div className="space-y-6">
                <LevelChoice value={level} onChange={setLevel} error={errors.confidentiality_level} />
                {level === 'confidencial' && <Team people={people} error={errors.member_ids} />}
            </div>
        </Fieldset>
    );
}
