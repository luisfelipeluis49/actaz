import { Form } from '@inertiajs/react';

import { PortalAuthCard } from '../../components/portal/PortalAuthCard';
import { Button, FormField, Input } from '../../components/ui';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

interface Props {
    firm: { name: string };
}

function CodeFields({ errors }: { errors: Record<string, string | undefined> }) {
    return (
        <>
            <FormField id="portal-code-email" label={portalStrings.code.emailLabel} error={errors.email}>
                <Input name="email" type="email" required autoComplete="email" />
            </FormField>
            <FormField id="portal-otp-code" label={portalStrings.code.codeLabel} error={errors.code}>
                <Input
                    name="code"
                    type="text"
                    inputMode="numeric"
                    required
                    maxLength={12}
                    placeholder={portalStrings.code.codePlaceholder}
                    className="tracking-widest tabular-nums"
                />
            </FormField>
        </>
    );
}

export default function PortalCode({ firm }: Props) {
    return (
        <PortalLayout title={portalStrings.code.title} firmName={firm.name}>
            <PortalAuthCard
                title={portalStrings.code.title}
                subtitle={portalStrings.code.subtitle}
                footerHref="/portal/entrar"
                footerLabel={portalStrings.code.backToLogin}
            >
                <Form action="/portal/codigo" method="post" className="mt-6 space-y-4">
                    {({ errors, processing }) => (
                        <>
                            <CodeFields errors={errors} />
                            <Button type="submit" size="lg" disabled={processing} className="w-full">
                                {processing ? portalStrings.code.submitting : portalStrings.code.submit}
                            </Button>
                        </>
                    )}
                </Form>
            </PortalAuthCard>
        </PortalLayout>
    );
}
