import { type ChangeEvent, type MutableRefObject, useRef, useState } from 'react';

import { assistenteText as text } from '../i18n/assistente';
import { FileInput } from './law/tools/FileInput';
import { Button } from './ui';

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

function preferredAudioMime(): string {
    if (MediaRecorder.isTypeSupported('audio/webm')) {
        return 'audio/webm';
    }
    return MediaRecorder.isTypeSupported('audio/ogg') ? 'audio/ogg' : '';
}

function recordingSupported(): boolean {
    if (typeof window === 'undefined' || !window.MediaRecorder) {
        return false;
    }
    return typeof navigator.mediaDevices?.getUserMedia === 'function';
}

type RecorderRefs = {
    recorder: MutableRefObject<MediaRecorder | null>;
    stream: MutableRefObject<MediaStream | null>;
    chunks: MutableRefObject<Blob[]>;
};

function wireRecorder(recorder: MediaRecorder, mime: string, refs: RecorderRefs, finish: (file: File | null) => void) {
    refs.chunks.current = [];
    recorder.ondataavailable = (event) => {
        if (event.data.size > 0) {
            refs.chunks.current.push(event.data);
        }
    };
    recorder.onstop = () => {
        const type = recorder.mimeType || mime || 'audio/webm';
        const ext = type.includes('ogg') ? 'ogg' : 'webm';
        const blob = new Blob(refs.chunks.current, { type });
        refs.stream.current?.getTracks().forEach((track) => track.stop());
        refs.stream.current = null;
        refs.recorder.current = null;
        finish(blob.size > 0 ? new File([blob], `gravacao-${Date.now()}.${ext}`, { type }) : null);
    };
}

function useAudioRecorder(onRecorded: (file: File) => void) {
    const [recording, setRecording] = useState(false);
    const [recordError, setRecordError] = useState<string | null>(null);
    const refs: RecorderRefs = { recorder: useRef(null), stream: useRef(null), chunks: useRef([]) };

    async function start() {
        setRecordError(null);
        if (!recordingSupported()) {
            setRecordError(text.recordingUnsupported);
            return;
        }
        try {
            const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
            refs.stream.current = stream;
            const mime = preferredAudioMime();
            const recorder = mime ? new MediaRecorder(stream, { mimeType: mime }) : new MediaRecorder(stream);
            wireRecorder(recorder, mime, refs, (file) => {
                if (file) onRecorded(file);
                setRecording(false);
            });
            refs.recorder.current = recorder;
            recorder.start();
            setRecording(true);
        } catch {
            setRecordError(text.recordingDenied);
        }
    }

    return { recording, recordError, start, stop: () => refs.recorder.current?.stop() };
}

function FileList({ files, onChange }: { files: File[]; onChange: (files: File[]) => void }) {
    return (
        <ul className="divide-y divide-border rounded-control border border-border bg-surface-subtle">
            {files.map((file, index) => (
                <li key={`${file.name}-${index}`} className="flex items-center justify-between gap-3 px-3 py-2 text-xs">
                    <span className="truncate font-medium text-foreground">
                        {file.name} ({formatBytes(file.size)})
                    </span>
                    <button
                        type="button"
                        onClick={() => onChange(files.filter((_, i) => i !== index))}
                        className="ax-focus-ring rounded-control font-medium text-danger hover:underline"
                    >
                        {text.removeAttachment}
                    </button>
                </li>
            ))}
        </ul>
    );
}

type PickerProps = Pick<Props, 'files' | 'onChange'> & {
    isBlocked: boolean;
    recorder: ReturnType<typeof useAudioRecorder>;
};

function RecordControl({ files, isBlocked, recorder }: Omit<PickerProps, 'onChange'>) {
    const { recording } = recorder;
    return (
        <>
            <Button
                size="sm"
                variant="secondary"
                disabled={isBlocked || (!recording && files.length >= 5)}
                onClick={recording ? recorder.stop : recorder.start}
            >
                {recording ? text.stopRecording : text.recordAudio}
            </Button>
            {recording && (
                <span role="status" className="text-xs font-medium text-danger">
                    {text.recordingInProgress}
                </span>
            )}
        </>
    );
}

function AttachmentPicker({ files, onChange, isBlocked, recorder }: PickerProps) {
    const addFiles = (event: ChangeEvent<HTMLInputElement>) => {
        const selected = Array.from(event.target.files ?? []);
        if (selected.length > 0) {
            onChange([...files, ...selected].slice(0, 5));
        }
        event.target.value = '';
    };
    return (
        <>
            <div className="flex flex-wrap items-center gap-3">
                <FileInput
                    id="attachments"
                    name="attachments"
                    multiple
                    accept={ACCEPT}
                    disabled={isBlocked || files.length >= 5}
                    aria-describedby="attachments-hint"
                    onChange={addFiles}
                    className="w-auto"
                />
                <RecordControl files={files} isBlocked={isBlocked} recorder={recorder} />
            </div>
            <p id="attachments-hint" className="text-xs text-foreground-muted">
                {text.attachmentsHint}
            </p>
        </>
    );
}

export default function AssistenteAttachments({ files, onChange, disabled, sealedBlocked, error }: Props) {
    const recorder = useAudioRecorder((file) => onChange([...files, file].slice(0, 5)));
    const isBlocked = Boolean(disabled || sealedBlocked);
    return (
        <div className="space-y-2">
            <label htmlFor="attachments" className="block text-sm font-medium text-foreground">
                {text.attachmentsLabel}
            </label>
            {sealedBlocked ? (
                <p
                    role="note"
                    className="rounded-control border border-warning/40 bg-warning-subtle px-3 py-2 text-xs text-warning-emphasis"
                >
                    {text.sealedAttachmentWarning}
                </p>
            ) : (
                <AttachmentPicker files={files} onChange={onChange} isBlocked={isBlocked} recorder={recorder} />
            )}
            {files.length > 0 && <FileList files={files} onChange={onChange} />}
            {(error || recorder.recordError) && (
                <p role="alert" className="text-sm text-danger">
                    {error || recorder.recordError}
                </p>
            )}
        </div>
    );
}
