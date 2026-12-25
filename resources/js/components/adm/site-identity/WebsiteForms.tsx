import { Form } from '@inertiajs/react';

import { siteIdentityText } from '../../../i18n/siteIdentity';
import { Button, Section, Textarea } from '../../ui';
import { checkClass, errorText, labelClass, mutedText } from '../AdmUi';
import { cardWidth, ExternalLink, FieldError, IdentityField, RevisionField, useFormRevision } from './fields';
import type { Website } from './types';

const text = siteIdentityText.website;

type Props = { base: string; website: Website };
type Errors = Record<string, string | undefined>;

/** The switch "Site público": its own form, so that saving texts never puts a website online. */
export function WebsiteSwitch({ base, website: { enabled } }: Props) {
    return (
        <Section title={text.switchTitle} className={cardWidth}>
            <p className={mutedText}>{text.switchHelp}</p>
            <p className="mt-2 mb-3 text-sm font-medium text-foreground">{enabled ? text.on : text.off}</p>
            <Form action={`${base}/website-status`} method="post" options={{ preserveScroll: true }}>
                {({ errors, processing }) => (
                    <div className="flex flex-wrap items-center gap-4">
                        <input type="hidden" name="action" value={enabled ? 'disable' : 'enable'} />
                        <Button type="submit" variant="secondary" disabled={processing}>
                            {processing ? siteIdentityText.saving : enabled ? text.disable : text.enable}
                        </Button>
                        {enabled && <ExternalLink href="/">{text.view}</ExternalLink>}
                        <p role="alert" className={errorText}>
                            {errors.action}
                        </p>
                    </div>
                )}
            </Form>
        </Section>
    );
}

function ContactFields({ website, errors }: { website: Website; errors: Errors }) {
    return (
        <>
            <IdentityField
                name="phone"
                label={text.phone}
                type="tel"
                error={errors.phone}
                defaultValue={website.phone ?? ''}
                maxLength={30}
            />
            <IdentityField
                name="email"
                label={text.email}
                type="email"
                error={errors.email}
                defaultValue={website.email ?? ''}
                maxLength={254}
            />
            <IdentityField
                name="address"
                label={text.address}
                error={errors.address}
                defaultValue={website.address ?? ''}
                maxLength={200}
            />
            <IdentityField
                name="office_hours"
                label={text.hours}
                error={errors.office_hours}
                defaultValue={website.office_hours ?? ''}
                maxLength={80}
            />
        </>
    );
}

function AreaFields({ website, error }: { website: Website; error?: string }) {
    return (
        <fieldset className="space-y-2" aria-describedby="practice_areas-help">
            <legend className={labelClass}>{text.areas}</legend>
            <p id="practice_areas-help" className={mutedText}>
                {text.areasHelp}
            </p>
            {website.area_options.map(({ slug, title }) => (
                <label key={slug} className="flex items-center gap-2 text-sm">
                    <input
                        type="checkbox"
                        name="practice_areas[]"
                        value={slug}
                        defaultChecked={website.practice_areas.includes(slug)}
                        className={checkClass}
                    />
                    {title}
                </label>
            ))}
            <FieldError name="practice_areas">{error}</FieldError>
        </fieldset>
    );
}

function LawyersField({ website, error }: { website: Website; error?: string }) {
    const lines = website.lawyers.map(({ state, number, name }) => `${state} ${number} ${name}`);
    return (
        <div className="space-y-1">
            <label className={`block ${labelClass}`} htmlFor="lawyers">
                {text.lawyers}
            </label>
            <p id="lawyers-help" className={mutedText}>
                {text.lawyersHelp}
            </p>
            <Textarea
                id="lawyers"
                name="lawyers"
                rows={4}
                maxLength={5000}
                defaultValue={lines.join('\n')}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? 'lawyers-help lawyers-error' : 'lawyers-help'}
            />
            <FieldError name="lawyers">{error}</FieldError>
        </div>
    );
}

/** What the website shows. A field left empty has no place on the website. */
export function WebsiteContentForm({ base, website }: Props) {
    const { revision, onSuccess } = useFormRevision(website.revision);
    return (
        <Section title={text.contentTitle} className={cardWidth}>
            <p className={mutedText}>{text.contentHelp}</p>
            {!website.saved && <p className={mutedText}>{text.contentUnsaved}</p>}
            <Form
                action={`${base}/website`}
                method="put"
                onSuccess={onSuccess}
                className="mt-4 flex flex-col gap-5"
                options={{ preserveScroll: true }}
            >
                {({ errors, processing }) => (
                    <>
                        <ContactFields website={website} errors={errors} />
                        <AreaFields website={website} error={errors.practice_areas} />
                        <LawyersField website={website} error={errors.lawyers} />
                        <RevisionField revision={revision} error={errors.revision} />
                        <Button type="submit" disabled={processing} className="self-start">
                            {processing ? siteIdentityText.saving : text.save}
                        </Button>
                    </>
                )}
            </Form>
        </Section>
    );
}
