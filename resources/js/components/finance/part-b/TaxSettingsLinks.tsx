import { Link } from '@inertiajs/react';

import { TAX_SETTINGS } from '../../../i18n/impostos';
import { invoicingText as text } from '../../../i18n/invoicing';
import { type FirmNfseSettings, nfseState } from './invoicing-types';

const link = 'ax-focus-ring rounded-control font-medium text-primary underline underline-offset-4';

/** The settings behind the taxes and the notes of this page, which used to be here (#519). `nfse` is for administrators. */
export function TaxSettingsLinks({ nfse }: { nfse?: FirmNfseSettings }) {
    return (
        <nav aria-label={text.taxSettings} className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
            <Link className={link} href={`${TAX_SETTINGS}#iss`}>
                {text.issSettings}
            </Link>
            {nfse && (
                <span>
                    <Link className={link} href={`${TAX_SETTINGS}#nfse`}>
                        {text.nfseSettings}
                    </Link>{' '}
                    <span className="text-foreground-muted">({nfseState(nfse)})</span>
                </span>
            )}
        </nav>
    );
}
