// mtltest: does the GPU execute work, and is the completion reported?
// For a blit fill and a compute kernel: commit, then poll the shared buffer and the command buffer status
// for up to 15 s each, printing when the data appeared and when the status reached "completed".
// Build: clang -fobjc-arc -arch x86_64 -mmacosx-version-min=13.0 -framework Metal -framework Foundation mtltest.m -o mtltest
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <mach/mach_time.h>

static double now_ms(void) {
    static mach_timebase_info_data_t tb;
    if (!tb.denom) mach_timebase_info(&tb);
    return (double)mach_absolute_time() * tb.numer / tb.denom / 1e6;
}

static const char *st(MTLCommandBufferStatus s) {
    switch (s) {
    case MTLCommandBufferStatusNotEnqueued: return "notEnqueued";
    case MTLCommandBufferStatusEnqueued: return "enqueued";
    case MTLCommandBufferStatusCommitted: return "committed";
    case MTLCommandBufferStatusScheduled: return "scheduled";
    case MTLCommandBufferStatusCompleted: return "completed";
    case MTLCommandBufferStatusError: return "error";
    }
    return "?";
}

// poll buffer word 0 for `want` and the status for completed, up to 15 s
static void watch(const char *name, id<MTLCommandBuffer> cb, volatile uint32_t *p, uint32_t want) {
    __block double done_cb = -1;
    [cb addCompletedHandler:^(id<MTLCommandBuffer> c) { done_cb = now_ms(); }];
    double t0 = now_ms();
    [cb commit];
    double data_at = -1, status_at = -1;
    MTLCommandBufferStatus last = cb.status;
    printf("%s: committed, status %s\n", name, st(last));
    while (now_ms() - t0 < 15000) {
        if (data_at < 0 && p[0] == want) data_at = now_ms() - t0;
        MTLCommandBufferStatus s = cb.status;
        if (s != last) { printf("%s: status %s at %.1f ms\n", name, st(s), now_ms() - t0); last = s; }
        if (s == MTLCommandBufferStatusCompleted && status_at < 0) status_at = now_ms() - t0;
        if (data_at >= 0 && status_at >= 0 && done_cb >= 0) break;
        usleep(1000);
    }
    printf("%s: data %s (word0=0x%08x) %s; status %s; completed handler %s\n", name,
           data_at >= 0 ? "WRITTEN" : "NOT written", p[0],
           data_at >= 0 ? [[NSString stringWithFormat:@"at %.1f ms", data_at] UTF8String] : "",
           st(cb.status),
           done_cb >= 0 ? [[NSString stringWithFormat:@"ran at %.1f ms", done_cb - t0] UTF8String] : "did NOT run");
    if (cb.error) printf("%s: error %s\n", name, cb.error.description.UTF8String);
    fflush(stdout);
}

int main(void) {
    @autoreleasepool {
        setvbuf(stdout, NULL, _IOLBF, 0);
        NSArray<id<MTLDevice>> *all = MTLCopyAllDevices();
        printf("devices: %lu\n", (unsigned long)all.count);
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        if (!dev) { printf("no Metal device\n"); return 1; }
        printf("device: %s lowPower=%d headless=%d registryID=0x%llx\n", dev.name.UTF8String, dev.lowPower, dev.headless, dev.registryID);
        id<MTLCommandQueue> q = [dev newCommandQueue];
        id<MTLBuffer> buf = [dev newBufferWithLength:4096 options:MTLResourceStorageModeShared];
        volatile uint32_t *p = (volatile uint32_t *)buf.contents;
        memset((void *)p, 0, 4096);

        // 1. blit fill (no shader compiler involved)
        id<MTLCommandBuffer> cb = [q commandBuffer];
        id<MTLBlitCommandEncoder> be = [cb blitCommandEncoder];
        [be fillBuffer:buf range:NSMakeRange(0, 4096) value:0xAB];
        [be endEncoding];
        watch("blit", cb, p, 0xABABABABu);

        // 2. compute kernel (goes through MTLCompilerService)
        memset((void *)p, 0, 4096);
        NSError *err = nil;
        NSString *src = @"#include <metal_stdlib>\nusing namespace metal;\n"
                         "kernel void k(device uint *o [[buffer(0)]], uint i [[thread_position_in_grid]]) { o[i] = 0x12345678u + i; }\n";
        double c0 = now_ms();
        id<MTLLibrary> lib = [dev newLibraryWithSource:src options:nil error:&err];
        printf("compile: %s in %.1f ms %s\n", lib ? "ok" : "FAILED", now_ms() - c0, err ? err.description.UTF8String : "");
        if (!lib) return 2;
        id<MTLComputePipelineState> ps = [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"k"] error:&err];
        if (!ps) { printf("pipeline FAILED %s\n", err.description.UTF8String); return 3; }
        cb = [q commandBuffer];
        id<MTLComputeCommandEncoder> ce = [cb computeCommandEncoder];
        [ce setComputePipelineState:ps];
        [ce setBuffer:buf offset:0 atIndex:0];
        [ce dispatchThreads:MTLSizeMake(1024, 1, 1) threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
        [ce endEncoding];
        watch("compute", cb, p, 0x12345678u);
        printf("compute: word1=0x%08x word1023=0x%08x\n", p[1], p[1023]);
    }
    return 0;
}
