import { useRef, useState } from 'react';
import { assistenteText as text } from '../i18n/assistente';

interface Props {
    files: File[];
    onChange: (files: File[]) => void;
    disabled?: boolean;
    sealedBlocked?: boolean;
    error?: string;
}

const ACCEPT =
    '.pdf,image/jpeg,image/png,image/webp,image/heic,image/heif,audio/mpeg,audio/mp3,audio/wav,audio/m4a,audio/ogg,audio/webm,video/mp4,video/webm';

function formatBytes(bytes: number): string {
    if (bytes < 1024) {
        return `${bytes} B`;
    }
    if (bytes < 1024 * 1024) {
        return `${Math.round(bytes / 1024)} KB`;
    }
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export default function AssistenteAttachments({ files, onChange, disabled, sealedBlocked, error }: Props) {
    const [recording, setRecording] = useState(false);
    const [recordError, setRecordError] = useState<string | null>(null);
    const recorderRef = useRef<MediaRecorder | null>(null);
    const streamRef = useRef<MediaStream | null>(null);
    const chunksRef = useRef<Blob[]>([]);

    const isBlocked = Boolean(disabled || sealedBlocked);

    async function startRecording() {
        setRecordError(null);
        if (typeof window === 'undefined' || !navigator.mediaDevices?.getUserMedia || !window.MediaRecorder) {
            setRecordError(text.recordingUnsupported);
            return;
        }
        try {
            const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
            streamRef.current = stream;
            const preferredMime = MediaRecorder.isTypeSupported('audio/webm')
                ? 'audio/webm'
                : MediaRecorder.isTypeSupported('audio/ogg')
                  ? 'audio/ogg'
                  : '';
            const recorder = preferredMime
                ? new MediaRecorder(stream, { mimeType: preferredMime })
                : new MediaRecorder(stream);
            chunksRef.current = [];
            recorder.ondataavailable = (event) => {
                if (event.data.size > 0) {
                    chunksRef.current.push(event.data);
                }
            };
            recorder.onstop = () => {
                const mime = recorder.mimeType || preferredMime || 'audio/webm';
                const ext = mime.includes('ogg') ? 'ogg' : 'webm';
                const blob = new Blob(chunksRef.current, { type: mime });
                if (blob.size > 0) {
                    const file = new File([blob], `gravacao-${Date.now()}.${ext}`, { type: mime });
                    onChange([...files, file].slice(0, 5));
                }
                streamRef.current?.getTracks().forEach((track) => track.stop());
                streamRef.current = null;
                recorderRef.current = null;
                setRecording(false);
            };
            recorderRef.current = recorder;
            recorder.start();
            setRecording(true);
        } catch {
            setRecordError(text.recordingDenied);
        }
    }

    function stopRecording() {
        recorderRef.current?.stop();
    }

    return (
        <div className="space-y-2">
            <label htmlFor="attachments" className="block text-sm font-medium text-slate-900">
                {text.attachmentsLabel}
            </label>
            {sealedBlocked ? (
                <p
                    role="note"
                    className="rounded-md border border-amber-300 bg-amber-50 px-3 py-2 text-xs text-slate-900"
                >
                    {text.sealedAttachmentWarning}
                </p>
            ) : (
                <>
                    <div className="flex flex-wrap items-center gap-3">
                        <input
                            id="attachments"
                            name="attachments"
                            type="file"
                            multiple
                            accept={ACCEPT}
                            disabled={isBlocked || files.length >= 5}
                            aria-describedby="attachments-hint"
                            onChange={(event) => {
                                const selected = Array.from(event.target.files ?? []);
                                if (selected.length > 0) {
                                    onChange([...files, ...selected].slice(0, 5));
                                }
                                event.target.value = '';
                            }}
                            className="block text-sm text-slate-700 file:mr-3 file:rounded-md file:border file:border-slate-300 file:bg-slate-50 file:px-3 file:py-1.5 file:text-sm file:font-medium file:text-slate-900 hover:file:bg-slate-100"
                        />
                        <button
                            type="button"
                            disabled={isBlocked || (!recording && files.length >= 5)}
                            onClick={recording ? stopRecording : startRecording}
                            className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-900 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-indigo-700 disabled:opacity-50"
                        >
                            {recording ? text.stopRecording : text.recordAudio}
                        </button>
                        {recording && (
                            <span role="status" className="text-xs font-medium text-red-700">
                                {text.recordingInProgress}
                            </span>
                        )}
                    </div>
                    <p id="attachments-hint" className="text-xs text-slate-600">
                        {text.attachmentsHint}
                    </p>
                </>
            )}

            {files.length > 0 && (
                <ul className="divide-y divide-slate-200 rounded-md border border-slate-200 bg-slate-50">
                    {files.map((file, index) => (
                        <li
                            key={`${file.name}-${index}`}
                            className="flex items-center justify-between gap-3 px-3 py-2 text-xs"
                        >
                            <span className="truncate font-medium text-slate-900">
                                {file.name} ({formatBytes(file.size)})
                            </span>
                            <button
                                type="button"
                                onClick={() => onChange(files.filter((_, i) => i !== index))}
                                className="font-medium text-red-700 hover:underline"
                            >
                                {text.removeAttachment}
                            </button>
                        </li>
                    ))}
                </ul>
            )}

            {(error || recordError) && (
                <p role="alert" className="text-sm text-red-700">
                    {error || recordError}
                </p>
            )}
        </div>
    );
}
