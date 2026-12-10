import Badge from '@/components/Badge'
import Button from '@/components/Button'
import Card, { CardBody, CardFooter } from '@/components/Card'
import Divider from '@/components/Divider'
import Icon from '@/components/Icon'
import InfoTooltip from '@/components/InfoTooltip'
import Progress, { CircularProgress } from '@/components/Progress'
import Spinner from '@/components/Spinner'
import Tooltip from '@/components/Tooltip'

export default function FeedbackSection() {
  return (
    <div className="flex flex-col gap-5">
      <div>
        <h2 className="text-xl font-semibold">Feedback & Display</h2>
        <p className="text-xs text-zinc-500 dark:text-zinc-400">
          Card, Divider, Progress, CircularProgress, Spinner, Badge, Tooltip,
          InfoTooltip, and Toast pills
        </p>
      </div>

      {/* 1. Card & Divider */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          Card & Divider
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 grid grid-cols-2 gap-4 items-start">
          <Card className="w-full">
            <CardBody className="gap-1 p-3">
              <div className="text-sm font-medium">Output Summary</div>
              <div className="text-xs text-zinc-500 dark:text-zinc-400">
                128.4 MB → 24.1 MB (81% saved)
              </div>
            </CardBody>
            <Divider />
            <CardFooter className="px-3 py-2 flex items-center justify-between text-xs text-zinc-500 dark:text-zinc-400">
              <span>H.265 · 1080p</span>
              <span className="text-primary font-medium">Ready</span>
            </CardFooter>
          </Card>

          <Card className="w-full px-3 py-3 shadow-none border-1 dark:border-none">
            <div className="text-xs font-medium mb-2">
              Flat Settings Card + Vertical Divider
            </div>
            <div className="flex items-center gap-4">
              <div>
                <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                  Compressed
                </div>
                <div className="text-base font-bold">8 / 12</div>
              </div>
              <Divider orientation="vertical" className="h-8" />
              <div>
                <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                  Size Saved
                </div>
                <div className="text-base font-bold text-primary">
                  312 MB (64%)
                </div>
              </div>
            </div>
          </Card>
        </div>
      </section>

      {/* 2. Progress, CircularProgress & Spinner */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          Progress, CircularProgress & Spinner
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 flex items-center gap-6">
          <div className="flex-1 flex flex-col gap-3">
            <Progress size="sm" value={68} aria-label="Encoding progress" />
            <Progress
              size="md"
              value={42}
              label="Compressing video..."
              showValueLabel
              aria-label="Compressing video"
            />
            <Progress
              size="sm"
              color="success"
              value={100}
              aria-label="Completed"
            />
          </div>

          <Divider orientation="vertical" className="h-16" />

          <div className="flex items-center gap-4">
            <CircularProgress
              size="sm"
              value={35}
              strokeWidth={3}
              aria-label="Small progress"
            />
            <CircularProgress
              size="md"
              value={68}
              strokeWidth={3}
              showValueLabel
              aria-label="Medium progress"
            />
            <CircularProgress
              size="lg"
              value={84}
              strokeWidth={3}
              showValueLabel
              aria-label="Large progress"
            />
          </div>

          <Divider orientation="vertical" className="h-16" />

          <div className="flex items-center gap-4">
            <Spinner size="sm" />
            <Spinner size="md" />
            <Spinner size="lg" />
          </div>
        </div>
      </section>

      {/* 3. Badge, Tooltip & InfoTooltip */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          Badge, Tooltip & InfoTooltip
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 flex flex-wrap items-center gap-6">
          <div className="flex items-center gap-4">
            <Badge
              color="primary"
              content=""
              placement="bottom-right"
              shape="circle"
            >
              <Button isIconOnly size="sm" variant="flat">
                <Icon name="setting" size={20} />
              </Button>
            </Badge>
            <Badge color="danger" content="3" shape="circle">
              <Button isIconOnly size="sm" variant="flat">
                <Icon name="video" size={20} />
              </Button>
            </Badge>
            <Badge color="success" content="12" shape="rectangle">
              <Button isIconOnly size="sm" variant="flat">
                <Icon name="image" size={20} />
              </Button>
            </Badge>
          </div>

          <Divider orientation="vertical" className="h-8" />

          <div className="flex items-center gap-4">
            <div className="flex items-center gap-1.5 text-xs">
              <span>Hardware Acceleration</span>
              <InfoTooltip content="Uses Apple VideoToolbox for faster H.264/HEVC encoding." />
            </div>
            <div className="flex items-center gap-1.5 text-xs">
              <span>HDR Tone Mapping</span>
              <InfoTooltip
                variant="warning"
                content="Target container does not preserve 10-bit HDR metadata."
              />
            </div>
          </div>

          <Divider orientation="vertical" className="h-8" />

          <Tooltip content="Open Settings (⌘ ,)" delay={150}>
            <Button size="sm" variant="flat">
              Hover for Tooltip
            </Button>
          </Tooltip>
        </div>
      </section>

      {/* 4. Toast Pills (Sonner richColors style) */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          Toast Pills (Default, Success, Error, Warning, Info)
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 flex flex-wrap items-center gap-3">
          <div className="inline-flex items-center gap-2 rounded-[3rem] px-4 py-2 text-xs font-medium bg-white dark:bg-zinc-900 border border-zinc-200 dark:border-zinc-800 shadow-sm text-foreground">
            Copied to clipboard
          </div>
          <div className="inline-flex items-center gap-2 rounded-[3rem] px-4 py-2 text-xs font-medium bg-[#ecfdf3] dark:bg-[#052e16] border border-[#bbf7d0] dark:border-[#14532d] text-[#15803d] dark:text-[#86efac] shadow-sm">
            <Icon name="tick" size={14} />
            Saved 3 compressed files
          </div>
          <div className="inline-flex items-center gap-2 rounded-[3rem] px-4 py-2 text-xs font-medium bg-[#fef2f2] dark:bg-[#450a0a] border border-[#fecaca] dark:border-[#7f1d1d] text-[#b91c1c] dark:text-[#fca5a5] shadow-sm">
            <Icon name="error" size={14} />
            FFmpeg exited with code 1
          </div>
          <div className="inline-flex items-center gap-2 rounded-[3rem] px-4 py-2 text-xs font-medium bg-[#fffbeb] dark:bg-[#451a03] border border-[#fde68a] dark:border-[#78350f] text-[#b45309] dark:text-[#fcd34d] shadow-sm">
            <Icon name="warning" size={14} />
            Output is larger than original
          </div>
          <div className="inline-flex items-center gap-2 rounded-[3rem] px-4 py-2 text-xs font-medium bg-[#eff6ff] dark:bg-[#172554] border border-[#bfdbfe] dark:border-[#1e3a8a] text-[#1d4ed8] dark:text-[#93c5fd] shadow-sm">
            <Icon name="info" size={14} />
            Checking for updates...
          </div>
        </div>
      </section>
    </div>
  )
}
