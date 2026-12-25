import bold from '@pdfs/blood-pdf-fonts/serif-bold.bin';
import regular from '@pdfs/blood-pdf-fonts/serif.bin';

import { handle, type Env } from './handler.ts';

// Wrangler bundles .bin files as bytes. Only these two faces of the package are uploaded.
const FACES = { regular, bold };

export default { fetch: (request: Request, env: Env) => handle(request, env, FACES) };
