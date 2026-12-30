#version 450
// The sampler changes nothing about the numbers. Vulkan gives luma as green, blue-difference as blue, and
// red-difference as red.
layout(set = 0, binding = 0) uniform sampler2D picture;
layout(push_constant) uniform Numbers {
    vec2 used;
    float scale;
} numbers;
layout(location = 0) in vec2 place;
layout(location = 0) out vec4 luma;

void main() {
    luma = vec4(texture(picture, place).g * numbers.scale, 0.0, 0.0, 1.0);
}
