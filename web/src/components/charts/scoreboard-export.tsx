'use client';

import { ImageDown } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';

import {
  drawScoreboardImage,
  scoreboardImageSize,
  type ScoreboardImageOptions
} from './scoreboard-image';
import {
  Button,
  Checkbox,
  Dialog,
  DialogTrigger,
  IconButton,
  Select,
  showToast,
  Tooltip,
  TooltipTrigger
} from '@/components/ui';
import type { ScoreHistory, ScoreboardRow } from '@/lib/api/client';
import type { ScoreboardMatrix } from '@/lib/scoreboard-matrix';

type ExportFormat = 'image/jpeg' | 'image/png' | 'image/webp';

interface ScoreboardExportProps {
  eventName: string;
  history: ScoreHistory;
  matrix: ScoreboardMatrix;
  rows: readonly ScoreboardRow[];
}

function cssToken(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

function downloadCanvas(canvas: HTMLCanvasElement, format: ExportFormat, eventName: string) {
  const extension = format === 'image/jpeg' ? 'jpg' : format === 'image/webp' ? 'webp' : 'png';
  const filename = `${eventName.toLocaleLowerCase().replace(/[^a-z0-9]+/g, '-')}-scoreboard.${extension}`;

  canvas.toBlob(
    (blob) => {
      if (!blob) {
        showToast({
          title: 'Scoreboard image could not be created',
          tone: 'danger'
        });
        return;
      }

      const url = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = filename;
      anchor.click();
      URL.revokeObjectURL(url);
      showToast({
        title: 'Scoreboard image downloaded',
        tone: 'success'
      });
    },
    format,
    0.92
  );
}

export function ScoreboardExport({ eventName, history, matrix, rows }: ScoreboardExportProps) {
  const [format, setFormat] = useState<ExportFormat>('image/png');
  const [includeGraph, setIncludeGraph] = useState(true);
  const [includeHeader, setIncludeHeader] = useState(true);
  const [includeMatrix, setIncludeMatrix] = useState(true);
  const [scale, setScale] = useState(2);
  const [teamCount, setTeamCount] = useState(10);
  const previewRef = useRef<HTMLCanvasElement>(null);
  const options = useMemo<Omit<ScoreboardImageOptions, 'token'>>(
    () => ({
      eventName,
      history,
      includeGraph,
      includeHeader,
      includeMatrix,
      matrix,
      rows: rows.slice(0, teamCount)
    }),
    [eventName, history, includeGraph, includeHeader, includeMatrix, matrix, rows, teamCount]
  );
  const size = scoreboardImageSize({ ...options, token: cssToken });

  // The preview is the export itself, drawn once at screen density.
  useEffect(() => {
    const context = previewRef.current?.getContext('2d');

    if (context) {
      drawScoreboardImage(context, { ...options, token: cssToken });
    }
  }, [options]);

  function exportImage() {
    try {
      const canvas = document.createElement('canvas');
      canvas.width = size.width * scale;
      canvas.height = size.height * scale;
      const context = canvas.getContext('2d');

      if (!context) {
        throw new Error('Canvas is unavailable.');
      }

      context.scale(scale, scale);
      drawScoreboardImage(context, { ...options, token: cssToken });
      downloadCanvas(canvas, format, eventName);
    } catch (caught) {
      showToast({
        description: caught instanceof Error ? caught.message : undefined,
        title: 'Scoreboard image could not be created',
        tone: 'danger'
      });
    }
  }

  return (
    <DialogTrigger>
      <TooltipTrigger>
        <IconButton label="Export image">
          <ImageDown aria-hidden className="size-4" />
        </IconButton>
        <Tooltip>Export image</Tooltip>
      </TooltipTrigger>
      <Dialog
        actions={
          <>
            <Button slot="close" tone="quiet">
              Close
            </Button>
            <Button onPress={exportImage}>Download image</Button>
          </>
        }
        size="wide"
        title="Export scoreboard"
      >
        <div className="grid gap-6 lg:grid-cols-3">
          <div className="grid content-start gap-4">
            <Select
              label="Competitors"
              onSelectionChange={(key) => {
                setTeamCount(Number(key));
              }}
              options={[5, 10, 20, 50].map((value) => ({ id: value, label: `Top ${value}` }))}
              selectedKey={teamCount}
            />
            <Select
              label="Format"
              onSelectionChange={(key) => {
                setFormat(String(key) as ExportFormat);
              }}
              options={[
                { id: 'image/png', label: 'PNG' },
                { id: 'image/jpeg', label: 'JPEG' },
                { id: 'image/webp', label: 'WebP' }
              ]}
              selectedKey={format}
            />
            <Select
              label="Resolution"
              onSelectionChange={(key) => {
                setScale(Number(key));
              }}
              options={[1, 2, 3].map((value) => ({ id: value, label: `${value}×` }))}
              selectedKey={scale}
            />
            <Checkbox isSelected={includeHeader} onChange={setIncludeHeader}>
              Event name and time
            </Checkbox>
            <Checkbox isSelected={includeGraph} onChange={setIncludeGraph}>
              Score chart
            </Checkbox>
            <Checkbox isSelected={includeMatrix} onChange={setIncludeMatrix}>
              Solve matrix
            </Checkbox>
          </div>
          <div className="max-h-workspace overflow-auto rounded-md bg-surface-sunken p-3 lg:col-span-2">
            <canvas
              aria-label="Export preview"
              className="block h-auto w-full"
              height={size.height}
              ref={previewRef}
              role="img"
              width={size.width}
            />
          </div>
        </div>
      </Dialog>
    </DialogTrigger>
  );
}
