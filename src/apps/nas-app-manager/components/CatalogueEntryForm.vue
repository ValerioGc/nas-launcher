<script setup lang="ts">

import { computed, onMounted, ref, useTemplateRef, watch } from 'vue';
import { t } from '@/i18n';
import { appIcon } from '@/apps/registry';
import { APP_CATEGORIES, LOGO_MAX_BYTES, LOGO_TYPES } from '@/apps/nas-app-manager/types';
import type { CatalogueEntry, Provider } from '@/apps/nas-app-manager/types';

import CommonField from '@/components/commons/CommonField.vue';
import CommonIcon from '@/components/commons/CommonIcon.vue';
import CommonPasswordInput from '@/components/commons/CommonPasswordInput.vue';
import CommonSwitch from '@/components/commons/CommonSwitch.vue';
import successIcon from '@/assets/icons/status/success.svg';
import deleteIcon from '@/assets/icons/navigation/delete.svg';

interface Props {
  existing: boolean;
  tokenStored?: boolean;
  /** Whether another entry of the catalogue has this identifier. */
  duplicated?: boolean;
}

const PROVIDERS: Provider[] = ['github', 'gitlab'];

const props = withDefaults(defineProps<Props>(), {
  tokenStored: false,
  duplicated: false,
});
const entry = defineModel<CatalogueEntry>({ required: true });
const logo = defineModel<File | null | undefined>('logo');
/** A new token, null to remove it or nothing to keep it. */
const token = defineModel<string | null | undefined>('token');
const emit = defineEmits<{ apply: [] }>();
const form = useTemplateRef<HTMLFormElement>('form');
const logoError = ref('');
const chosen = ref('');

const preview = computed(() => {
  if (logo.value === null) {
    return appIcon(entry.value.id);
  }
  return chosen.value || appIcon(entry.value.id, entry.value.logo);
});

const hasLogo = computed(() => logo.value !== null && Boolean(logo.value || entry.value.logo));

const customToken = ref(props.tokenStored || typeof token.value === 'string');
const written = ref(typeof token.value === 'string' ? token.value : '');
const tokenKept = computed(() => props.tokenStored && token.value === undefined);
const tokenRemoved = computed(() => props.tokenStored && token.value === null);

watch(written, (value) => {
  if (!customToken.value) {
    return;
  }
  const trimmed = value.trim();
  if (trimmed) {
    token.value = trimmed;
  } else {
    token.value = props.tokenStored ? null : undefined;
  }
});

/** Unchecked, the stored token goes at the save. Checked again, it stays. */
watch(customToken, (checked) => {
  written.value = '';
  token.value = props.tokenStored && !checked ? null : undefined;
});

function dataUrl(file: File) {
  return new Promise<string>((resolve) => {
    const reader = new FileReader();
    reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '');
    reader.readAsDataURL(file);
  });
}

watch(
  logo,
  async (file) => {
    chosen.value = file ? await dataUrl(file) : '';
  },
  { immediate: true },
);

function choose(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) {
    return;
  }
  if (!LOGO_TYPES.includes(file.type)) {
    logoError.value = t('appLogoFormat');
  } else if (file.size > LOGO_MAX_BYTES) {
    logoError.value = t('appLogoTooLarge');
  } else {
    logoError.value = '';
    logo.value = file;
  }
}

onMounted(() => {
  form.value?.parentElement?.scrollTo?.({ top: 0 });
  form.value?.querySelector<HTMLElement>('input:not(:disabled)')?.focus({ preventScroll: true });
});

</script>

<template>
  <form
    id="catalogue_entry"
    ref="form"
    class="app_stack catalogue_entry"
    data-testid="catalogue_entry"
    @submit.prevent="emit('apply')"
  >
    <div class="catalogue_fields">
      <CommonField :error="props.duplicated ? t('appIdDuplicated') : ''">
        <label for="catalogue_id">{{ t('appId') }}</label>
        <input
          id="catalogue_id"
          v-model.trim="entry.id"
          required
          maxlength="64"
          pattern="[A-Za-z0-9_\-]+"
          :disabled="props.existing"
          data-testid="catalogue_id"
        />
      </CommonField>

      <CommonField>
        <label for="catalogue_name">{{ t('appName') }}</label>
        <input
          id="catalogue_name"
          v-model="entry.name"
          required
          maxlength="60"
          data-testid="catalogue_name"
        />
      </CommonField>

      <CommonField>
        <label for="catalogue_category">{{ t('appCategory') }}</label>
        <select
          id="catalogue_category"
          v-model="entry.category"
          :required="!props.existing"
          data-testid="catalogue_category"
        >
          <option :value="null" :disabled="!props.existing">
            {{ props.existing ? t('noCategory') : t('chooseCategory') }}
          </option>
          <option v-for="category in APP_CATEGORIES" :key="category" :value="category">
            {{ t(`category_${category}`) }}
          </option>
        </select>
      </CommonField>

      <CommonField>
        <label for="catalogue_provider">{{ t('appProvider') }}</label>
        <select id="catalogue_provider" v-model="entry.provider" data-testid="catalogue_provider">
          <option v-for="provider in PROVIDERS" :key="provider" :value="provider">
            {{ provider === 'github' ? 'GitHub' : 'GitLab' }}
          </option>
        </select>
      </CommonField>

      <CommonField>
        <label for="catalogue_repository">{{ t('appRepository') }}</label>
        <input
          id="catalogue_repository"
          v-model.trim="entry.repository"
          required
          maxlength="200"
          pattern="[\w.\-]+(/[\w.\-]+)+"
          data-testid="catalogue_repository"
        />
      </CommonField>

      <CommonField>
        <label for="catalogue_asset">{{ t('appAsset') }}</label>
        <input
          id="catalogue_asset"
          v-model.trim="entry.asset"
          required
          maxlength="200"
          :placeholder="t('appAssetHint')"
          data-testid="catalogue_asset"
        />
      </CommonField>

      <CommonField class="catalogue_logo_field" :error="logoError">
        <span>{{ t('appLogo') }}</span>
        <div class="catalogue_logo">
          <img :src="preview" alt="" data-testid="catalogue_logo_preview" />
          <div class="catalogue_logo_details">
            <dl>
              <div>
                <dt>{{ t('appLogoFormats') }}</dt>
                <dd>{{ t('appLogoFormatsValue') }}</dd>
              </div>
              <div>
                <dt>{{ t('appLogoMaxSize') }}</dt>
                <dd>{{ t('appLogoMaxSizeValue', { size: LOGO_MAX_BYTES / 1024 }) }}</dd>
              </div>
            </dl>
            <div class="app_toolbar">
              <input
                id="catalogue_logo"
                type="file"
                class="visually_hidden"
                :accept="LOGO_TYPES.join(',')"
                data-testid="catalogue_logo"
                @change="choose"
              />
              <label for="catalogue_logo" class="catalogue_logo_pick">
                {{ t('appLogoChoose') }}
              </label>
              <button
                v-if="hasLogo"
                type="button"
                data-testid="catalogue_logo_remove"
                @click="logo = null"
              >
                {{ t('appLogoRemove') }}
              </button>
            </div>
          </div>
        </div>
      </CommonField>
    </div>

    <CommonField>
      <label for="catalogue_info">{{ t('appInfo') }}</label>
      <textarea
        id="catalogue_info"
        v-model="entry.info"
        rows="3"
        maxlength="300"
        data-testid="catalogue_info"
      ></textarea>
    </CommonField>

    <fieldset class="catalogue_token" data-testid="catalogue_token">
      <CommonSwitch
        v-model="customToken"
        :label="t('customToken')"
        testid="catalogue_token_custom"
      />
      <p class="muted catalogue_token_note">{{ t('customTokenNote') }}</p>

      <template v-if="customToken">
        <div v-if="tokenKept" class="catalogue_token_state" data-testid="catalogue_token_set">
          <CommonIcon :src="successIcon" size="small" />
          <span>{{ t('customTokenSet') }}</span>
          <button
            type="button"
            class="app_icon_button"
            :aria-label="t('customTokenRemove')"
            :title="t('customTokenRemove')"
            data-testid="catalogue_token_remove"
            @click="token = null"
          >
            <CommonIcon :src="deleteIcon" size="small" />
          </button>
        </div>
        <CommonField v-else>
          <label for="catalogue_token_value">{{ t('tokenField') }}</label>
          <CommonPasswordInput
            id="catalogue_token_value"
            v-model="written"
            spellcheck="false"
            maxlength="512"
            data-testid="catalogue_token_input"
          />
        </CommonField>
      </template>
      <p
        v-if="tokenRemoved && !written"
        class="muted catalogue_token_note"
        data-testid="catalogue_token_removed"
      >
        {{ t('customTokenRemoved') }}
      </p>
    </fieldset>
  </form>
</template>

<style scoped lang="scss">

.catalogue_entry {
  @extend %panel_sunken;
  padding: $space_4;

  textarea {
    min-height: 0;
  }
}

.catalogue_logo_field {
  grid-column: 1 / -1;
}

.catalogue_token {
  @extend %stack;
  gap: $space_2;
  margin: 0;
  padding: 0;
  border: 0;
}

.catalogue_token_note {
  margin: 0;
  font-size: $text_label;
}

.catalogue_token_state {
  @extend %fx_base;
  gap: $space_2;
  color: var(--status-success);
}

.catalogue_logo {
  display: grid;
  grid-template-columns: $space_8 * 4 minmax(0, 1fr);
  align-items: center;
  gap: $space_4;

  img {
    width: $space_8 * 4;
    height: $space_8 * 4;
    object-fit: contain;
  }

  input:focus-visible + label {
    @include focus-ring;
  }

  &_pick {
    @extend %button;
  }

  @media (max-width: $breakpoint_small) {
    grid-template-columns: 1fr;
  }
}

.catalogue_logo_details {
  @extend %stack;
  gap: $space_2;
  padding: $space_3;
  border: $border_thin solid var(--surface-border);
  border-radius: $radius_control;

  dl {
    @extend %stack;
    gap: $space_2 * 0.5;
    margin: 0;
  }

  dl > div {
    @extend %fx_base;
    flex-wrap: wrap;
    gap: $space_2;
  }

  dt {
    font-weight: 650;
    color: var(--theme-foreground);
  }

  dd {
    margin: 0;
  }
}

.catalogue_fields {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 14rem), 1fr));
  gap: $space_3;
}

</style>
