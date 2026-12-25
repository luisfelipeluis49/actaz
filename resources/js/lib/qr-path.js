import { encode } from 'uqr';

/** Light modules around the code. Readers need four (ISO/IEC 18004). */
const QUIET_ZONE = 4;

/**
 * The dark modules of the QR code of `text` as one SVG path, and the side of its square. It is computed here in the
 * page: nothing is sent anywhere.
 */
export function qrPath(text) {
    const { data, size } = encode(text, { ecc: 'M', border: QUIET_ZONE });
    const path = data.flatMap((row, y) => row.flatMap((dark, x) => (dark ? [`M${x} ${y}h1v1h-1z`] : []))).join('');
    return { path, size };
}
