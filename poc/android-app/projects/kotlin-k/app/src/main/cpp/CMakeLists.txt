cmake_minimum_required(VERSION 3.22)
project(kotlink CXX)
add_library(kotlink SHARED hello.cpp)
target_link_options(kotlink PRIVATE "-Wl,-z,max-page-size=16384")
