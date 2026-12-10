#include "sdk.h"
#include <pthread.h>

struct Registry {
    atomic_uint refs;
    Resource *resources;
    bool stopped;
};

static void free_native(Resource *resource) {
    switch (resource->kind) {
    case RESOURCE_CHANNEL: allblue_channel_free(resource->raw); break;
    case RESOURCE_HID: allblue_hid_free(resource->raw); break;
    case RESOURCE_NETWORK: allblue_process_network_free(resource->raw); break;
    case RESOURCE_OPEN_CONTROL: allblue_open_control_free(resource->raw); break;
    case RESOURCE_HID_OPEN_CONTROL: allblue_hid_open_control_free(resource->raw); break;
    case RESOURCE_SUBSCRIPTION: ab_subscription_close(resource->raw); break;
    }
    ab_flow_release(resource->flow);
    free(resource);
}

static void *retire(void *data) {
    free_native(data);
    return NULL;
}

void ab_resource_release(Resource *r) {
    if (!r || atomic_fetch_sub_explicit(&r->refs, 1, memory_order_acq_rel) != 1) return;
    if (!r->raw) {
        free(r);
        return;
    }
    pthread_t thread;
    if (pthread_create(&thread, NULL, retire, r) == 0) pthread_detach(thread);
    else free_native(r);
}

void ab_registry_release(Registry *registry) {
    if (registry && atomic_fetch_sub_explicit(&registry->refs, 1, memory_order_acq_rel) == 1) free(registry);
}

static void *shutdown_registry(void *data) {
    Resource *entry = data;
    while (entry) {
        Resource *next = entry->next;
        // Pending jobs and subscriptions can retain a channel after the
        // registry releases it. Close first so blocked I/O can finish.
        if (!entry->retiring) {
            switch (entry->kind) {
            case RESOURCE_CHANNEL: allblue_channel_close(entry->raw); break;
            case RESOURCE_HID: allblue_hid_close(entry->raw); break;
            case RESOURCE_NETWORK: allblue_process_network_release(entry->raw); break;
            case RESOURCE_OPEN_CONTROL: allblue_open_control_cancel(entry->raw); break;
            case RESOURCE_HID_OPEN_CONTROL: allblue_hid_open_control_cancel(entry->raw); break;
            case RESOURCE_SUBSCRIPTION: ab_subscription_stop(entry->raw); break;
            }
        }
        ab_resource_release(entry);
        entry = next;
    }
    return NULL;
}

static void stop_registry(void *data) {
    Registry *registry = data;
    if (registry->stopped) return;
    registry->stopped = true;
    Resource *resources = registry->resources;
    registry->resources = NULL;
    if (resources) {
        pthread_t thread;
        if (pthread_create(&thread, NULL, shutdown_registry, resources) == 0) pthread_detach(thread);
        else shutdown_registry(resources);
    }
}

static void cleanup_registry(napi_env env, void *data, void *hint) {
    (void)hint;
    Registry *registry = data;
    if (!registry->stopped) {
        if (env) napi_remove_env_cleanup_hook(env, stop_registry, registry);
        stop_registry(registry);
    }
    ab_registry_release(registry);
}

Registry *ab_registry(napi_env env) {
    Registry *registry = NULL;
    if (napi_get_instance_data(env, (void **)&registry) != napi_ok) return NULL;
    if (registry) return registry;
    registry = calloc(1, sizeof(*registry));
    if (!registry) return NULL;
    atomic_init(&registry->refs, 1);
    if (napi_add_env_cleanup_hook(env, stop_registry, registry) != napi_ok) {
        free(registry);
        return NULL;
    }
    if (napi_set_instance_data(env, registry, cleanup_registry, NULL) != napi_ok) {
        napi_remove_env_cleanup_hook(env, stop_registry, registry);
        free(registry);
        return NULL;
    }
    return registry;
}

Resource *ab_find_resource(napi_env env, napi_value value, ResourceKind kind, bool allow_retiring) {
    Registry *registry = ab_registry(env);
    int64_t id;
    if (registry && ab_number(env, value, 1, UINT32_MAX, &id)) {
        for (Resource *resource = registry->resources; resource; resource = resource->next) {
            if (resource->id == (uint32_t)id && resource->kind == kind && (allow_retiring || !resource->retiring)) {
                return resource;
            }
        }
    }
    return NULL;
}

Resource *ab_resource_new(ResourceKind kind) {
    Resource *r = calloc(1, sizeof(*r));
    if (r) {
        static atomic_uint_fast64_t sequence = 1;
        const uint64_t id = atomic_fetch_add_explicit(&sequence, 1, memory_order_relaxed);
        if (id > UINT32_MAX) {
            free(r);
            return NULL;
        }
        atomic_init(&r->refs, 1);
        r->kind = kind;
        r->id = (uint32_t)id;
    }
    return r;
}

bool ab_attach_resource(napi_env env, Resource *r) {
    Registry *registry = ab_registry(env);
    if (!registry || registry->stopped) return false;
    r->next = registry->resources;
    registry->resources = r;
    return true;
}

void ab_detach_resource(napi_env env, Resource *resource) {
    Registry *registry = ab_registry(env);
    if (!registry) return;
    for (Resource **entry = &registry->resources; *entry; entry = &(*entry)->next) {
        if (*entry == resource) {
            *entry = resource->next;
            ab_resource_release(resource);
            return;
        }
    }
}

Resource *ab_retain_resource(Resource *resource) {
    if (resource) atomic_fetch_add_explicit(&resource->refs, 1, memory_order_relaxed);
    return resource;
}


void ab_registry_retain(Registry *registry) {
    atomic_fetch_add_explicit(&registry->refs, 1, memory_order_relaxed);
}

bool ab_registry_stopped(const Registry *registry) {
    return registry->stopped;
}
