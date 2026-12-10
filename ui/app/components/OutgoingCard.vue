<script setup lang="ts">
import type { Leaving } from '~/utils/listRows'
import type { OutgoingView } from '~/utils/types'

/** A reply on its way, laid out as its copy in Sent will be once it arrives. `fallback`: its
 *  text alone, while (or if) the full view cannot be read. */
const props = defineProps<{ leaving: Leaving, label: string, fallback: string }>()

const { composeMailto } = useComposer()
const darkMail = useDarkMail()
const view = ref<OutgoingView | null>(null)
// Read once: the outbox forgets the message as soon as it has left.
watch(() => props.leaving.item.id, (id) => {
  view.value = null
  api.outgoingView(id).then((v) => {
    if (v && id === props.leaving.item.id) view.value = v
  }).catch(() => {})
}, { immediate: true })

const FIRST_RECIPIENTS = 3
const showAll = ref(false)
const recipients = computed(() => [...(view.value?.to ?? []), ...(view.value?.cc ?? [])])
const shown = computed(() => (showAll.value ? recipients.value : recipients.value.slice(0, FIRST_RECIPIENTS)))
const failed = computed(() => props.leaving.sentAt === null && props.leaving.item.state === 'failed')
const sent = computed(() => props.leaving.sentAt !== null)
</script>

<template>
  <article
    class="overflow-hidden rounded-2xl border bg-(--surface-card) shadow-xs dark:shadow-none"
    :class="failed ? 'border-error/50' : 'border-default'"
  >
    <div class="flex w-full items-start gap-3 border-b border-default/60 px-3.5 pt-3.5 pb-3 lg:px-4.5 lg:py-4">
      <MailAvatar :address="view?.from ?? null" />
      <div class="flex min-w-0 flex-1 flex-col gap-1">
        <div class="flex min-w-0 items-center gap-2">
          <div class="flex min-w-0 items-center gap-x-2 lg:flex-wrap">
            <AddressChip v-if="view?.from" :address="view.from" :account-id="leaving.item.account_id" sender header class="-ms-2 min-w-0" />
            <span v-else class="truncate text-[15px] font-bold text-highlighted">{{ $t('mail.threadView.outgoing.you') }}</span>
            <span v-if="view?.from?.name" class="hidden truncate text-[12.5px] text-muted lg:inline">{{ view.from.email }}</span>
          </div>
          <span class="flex-1" />
          <UIcon v-if="view?.attachments.length" name="i-lucide-paperclip" class="size-4 shrink-0 text-dimmed" />
          <span class="inline-flex shrink-0 items-center gap-1 text-xs" :class="failed ? 'text-error' : sent ? 'text-success' : 'text-muted'">
            <UIcon
              :name="sent ? 'i-lucide-check' : failed ? 'i-lucide-circle-alert' : 'i-lucide-loader-circle'"
              class="size-3.5"
              :class="!sent && !failed && 'animate-spin'"
            />
            {{ label }}
          </span>
        </div>
        <span v-if="view?.from?.name" class="truncate text-[12.5px] text-muted lg:hidden">{{ view.from.email }}</span>
        <div v-if="recipients.length" class="flex min-w-0 flex-wrap items-center gap-1.5 text-[12.5px] text-muted">
          <span class="w-14 shrink-0 text-xs text-muted">{{ $t('mail.messageCard.to') }}</span>
          <AddressChip v-for="a in shown" :key="a.email" :address="a" :account-id="leaving.item.account_id" class="text-sm" />
          <UButton
            v-if="!showAll && recipients.length > FIRST_RECIPIENTS"
            :label="$t('mail.messageCard.others', recipients.length - FIRST_RECIPIENTS)"
            size="xs"
            color="neutral"
            variant="outline"
            class="relative h-6 rounded-full px-2.25 text-[12.5px] font-semibold before:absolute before:-inset-3 lg:before:hidden"
            @click="showAll = true"
          />
        </div>
      </div>
    </div>

    <div class="px-4 pt-4 pb-4.5 lg:ps-16.5 lg:pe-5.5 lg:pt-5">
      <div class="max-w-180">
        <MailFrame
          v-if="view"
          :html="view.html"
          :plain="view.is_plain"
          :allow-remote="false"
          :hosts="view.image_hosts"
          :darken="darkMail.active.value"
          @mailto="composeMailto"
        />
        <p v-else-if="fallback" class="line-clamp-6 whitespace-pre-line text-sm text-default">{{ fallback }}</p>
        <div v-if="view?.attachments.length" class="mt-4 flex flex-wrap gap-2">
          <span
            v-for="(name, i) in view.attachments"
            :key="i"
            class="inline-flex max-w-64 items-center gap-1.5 rounded-lg border border-default px-2.5 py-1.5 text-sm text-toned"
          >
            <UIcon name="i-lucide-paperclip" class="size-4 shrink-0 text-dimmed" />
            <span class="truncate">{{ name }}</span>
          </span>
        </div>
      </div>
    </div>
  </article>
</template>
