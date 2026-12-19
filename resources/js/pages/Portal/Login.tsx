import { Form } from '@inertiajs/react';

import { PortalAuthCard } from '../../components/portal/PortalAuthCard';
import { Button, FormField, Input } from '../../components/ui';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

interface Props {
    firm: { name: string };
}

export default function PortalLogin({ firm }: Props) {
    return (
        <PortalLayout title={portalStrings.login.title} firmName={firm.name}>
            <PortalAuthCard
                title={portalStrings.login.title}
                subtitle={portalStrings.login.subtitle}
                footerHref="/portal/codigo"
                footerLabel={portalStrings.login.hasCodeLink}
            >
                <Form action="/portal/entrar" method="post" className="mt-6 space-y-4">
                    {({ errors, processing }) => (
                        <>
                            <FormField id="portal-email" label={portalStrings.login.emailLabel} error={errors.email}>
                                <Input
                                    name="email"
                                    type="email"
                                    required
                                    autoComplete="email"
                                    placeholder={portalStrings.login.emailPlaceholder}
                                />
                            </FormField>
                            <Button type="submit" size="lg" disabled={processing} className="w-full">
                                {processing ? portalStrings.login.submitting : portalStrings.login.submit}
                            </Button>
                        </>
                    )}
                </Form>
            </PortalAuthCard>
        </PortalLayout>
    );
}
