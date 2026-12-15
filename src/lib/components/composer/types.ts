import type { Attachment } from '../../types';

export interface ComposerAttachment {
  key: string;
  name: string;
  isImage: boolean;
  previewUrl?: string;
  uploading: boolean;
  attachment: Attachment | null;
  error?: string;
  upload?: () => Promise<Attachment>;
}
