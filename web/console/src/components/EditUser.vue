<!--
=========================================================
* © 2024 Ronan LE MEILLAT for SCTG Development
=========================================================
This website use:
- Vite, Vue3, FontAwesome 6, TailwindCss 3
- And many others
-->
<template>
    <Modal @modalOk="updateUser()" @modalCancel="closeModal()" :okLabel="t('common.save')" :title="t('admin.users.edit')">
        <div>
            <label for="name" class="block text-sm font-medium leading-6 text-gray-900">{{ t('admin.fields.username') }}</label>
            <div class="mt-2">
                <input v-model="name" id="name" name="name" type="text" required readonly
                    class="block w-full rounded-md border-0 py-1.5 text-gray-900 shadow-sm ring-1 ring-inset ring-gray-300 placeholder:text-gray-400 focus:ring-2 focus:ring-inset focus:ring-indigo-600 sm:text-sm sm:leading-6" />
            </div>
        </div>
        <div>
            <label for="password" class="block text-sm font-medium leading-6 text-gray-900">{{ t('admin.fields.password') }}</label>
            <div class="mt-2">
                <input v-model="password" id="passwors" name="password" type="password" required
                    class="block w-full rounded-md border-0 py-1.5 text-gray-900 shadow-sm ring-1 ring-inset ring-gray-300 placeholder:text-gray-400 focus:ring-2 focus:ring-inset focus:ring-indigo-600 sm:text-sm sm:leading-6" />
            </div>
        </div>
        <div>
            <label for="confirm-password" class="block text-sm font-medium leading-6 text-gray-900">{{ t('admin.fields.confirm') }}</label>
            <div class="mt-2">
                <input v-model="confirm_password" id="confirm_password" name="confirm_password" type="password" required
                    class="block w-full rounded-md border-0 py-1.5 text-gray-900 shadow-sm ring-1 ring-inset ring-gray-300 placeholder:text-gray-400 focus:ring-2 focus:ring-inset focus:ring-indigo-600 sm:text-sm sm:leading-6" />
            </div>
        </div>
        <div>
            <label for="email" class="block text-sm font-medium leading-6 text-gray-900">{{ t('admin.fields.email') }}</label>
            <div class="mt-2">
                <input v-model="email" id="email" name="email" type="text" required
                    class="block w-full rounded-md border-0 py-1.5 text-gray-900 shadow-sm ring-1 ring-inset ring-gray-300 placeholder:text-gray-400 focus:ring-2 focus:ring-inset focus:ring-indigo-600 sm:text-sm sm:leading-6" />
            </div>
        </div>
        <div>
            <label for="note" class="block text-sm font-medium leading-6 text-gray-900">{{ t('admin.fields.note') }}</label>
            <div class="mt-2">
                <input v-model="note" id="note" name="note" type="text"
                    class="block w-full rounded-md border-0 py-1.5 text-gray-900 shadow-sm ring-1 ring-inset ring-gray-300 placeholder:text-gray-400 focus:ring-2 focus:ring-inset focus:ring-indigo-600 sm:text-sm sm:leading-6" />
            </div>
        </div>
        <div>
            <label for="is_admin" class="block text-sm font-medium leading-6 text-gray-900">{{ t('admin.fields.administrator') }}</label>
            <div class="mt-2">
                <input v-model="is_admin" id="is_admin" name="is_admon" type="checkbox" required
                    class="block rounded-md border-0 py-1.5 text-gray-900 shadow-sm ring-1 ring-inset ring-gray-300 placeholder:text-gray-400 focus:ring-2 focus:ring-inset focus:ring-indigo-600 sm:text-sm sm:leading-6" />
            </div>
        </div>
        <div>
            <label for="grp" class="block text-sm font-medium leading-6 text-gray-900">{{ t('admin.fields.group') }}</label>
            <div class="mt-2">
                <select v-model="grp" id="grp" name="grp" required
                    class="block w-full rounded-md border-0 py-1.5 text-gray-900 shadow-sm ring-1 ring-inset ring-gray-300 placeholder:text-gray-400 focus:ring-2 focus:ring-inset focus:ring-indigo-600 sm:text-sm sm:leading-6">
                    <option v-for="group in groups" :key="group.guid" :value="group.name">
                        {{ group.name }}
                    </option>
                </select>
            </div>
        </div>
    </Modal>
</template>
<script setup lang="ts">
import { t } from '@/i18n';
import { onMounted } from 'vue';
import { ref } from 'vue';
import { UpdateUserRequest, UserApi, GroupApi, Group, UserListResponse } from '@/api';
import Modal from '@/components/Modal.vue';
import { useUserStore } from '@/stores/sctgDeskStore';

const userStore = useUserStore();
const name = ref("");
const password = ref("");
const confirm_password = ref("");
const email = ref("");
const note = ref("");
const is_admin = ref(false);
const grp = ref("");
const groups = ref([] as Group[]);
const groupApi = new GroupApi(userStore.api_configuration);

/**
 * Props
 * @prop {string} username: username to edit
 * @prop {string} uuid: uuid of the user to edit
 *
 * Emits
 * @event update_user_close: asks parent to close the modal
 * @event user_updated: emits when user is updated
 */
const emit = defineEmits(['update_user_close', 'user_updated'])
const props = withDefaults(defineProps<{
    username: string;
    uuid: string;
}>(),
    {
        username: '',
        uuid: ''
    })

/**
 * Loads the group list and the user together, then selects the user's own group.
 *
 * The two requests used to run independently, and the group list handler always reset the selection to the first
 * group. When it answered after the user request, the dialog showed "Default" whatever the real group was, and
 * saving any other field (a password, a note...) silently moved the user back to that group (issue #110).
 * Waiting for both answers makes the result independent of the network order.
 */
onMounted(async () => {
    const [groupsResponse, userRows] = await Promise.all([
        groupApi.groups(1, 4294967295),
        getUser(props.username),
    ]);
    groups.value = groupsResponse.data.data;
    // The name filter is a SQL LIKE ("_" and "%" are wildcards), so pick the row by guid instead of trusting [0].
    const row = userRows.find((u) => u.guid === props.uuid) ?? userRows[0];
    if (row) {
        name.value = row.name;
        email.value = row.email;
        is_admin.value = row.is_admin;
        note.value = row.note;
        grp.value = row.group_name;
    }
    // Fall back to the first group only when the user's group is unknown, so that the <select> is never empty.
    if (!groups.value.some((g) => g.name === grp.value) && groups.value.length > 0) {
        grp.value = groups.value[0].name;
    }
});

/**
 * Updates a user with the provided information.
 *
 * @return {void} This function does not return anything.
 */
function updateUser(): void {
    if (password.value != confirm_password.value) {
        alert(t('admin.users.mismatch'));
        return;
    }
    // Add user
    const user_request: UpdateUserRequest = {
        "uuid": props.uuid,
        "name": name.value,
        "password": password.value,
        "confirm-password": confirm_password.value,
        "email": email.value,
        "is_admin": is_admin.value,
        "note": note.value,
        "group_name": grp.value
    }
    const userApi = new UserApi(userStore.api_configuration);
    userApi.userUpdate(user_request).then((response) => {
        if (response.status == 200 && response.data.msg == "success") {
            // tell the parent to reload the list before closing, otherwise it keeps showing the old values
            emit('user_updated');
            closeModal();
        }
        else {
            alert(t('admin.users.updateFailed'));
        }
    }).catch((error) => {
        // the API answers with an HTTP error (404 for an unknown group, 409 when no active administrator would be
        // left): the modal stays open to retry
        alert(t(error?.response?.status === 409 ? 'admin.users.lastAdmin' : 'admin.users.updateFailed'));
    });
}

/**
 * Retrieves the list of users from the API.
 *
 * @return {Promise<UserListResponse[]>} A promise that resolves to the list of users.
 */
function getUser(username: string): Promise<UserListResponse[]> {
    const userApi = new UserApi(userStore.api_configuration);
    return new Promise<UserListResponse[]>((resolve, reject) => {
        userApi.users(1, 4294967295, undefined, username).then((response) => {
            if (response.status == 200 && response.data.msg == "success") {
                resolve(response.data.data);
            }
            else {
                resolve([] as UserListResponse[]);
            }
        }).catch((error) => {
            console.error(error);
            resolve([] as UserListResponse[]);
        });
    });
}
function closeModal() {
    emit('update_user_close')
}
</script>